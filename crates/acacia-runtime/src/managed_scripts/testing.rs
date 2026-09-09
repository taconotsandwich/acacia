use acacia_ecs::World;
#[cfg(not(target_arch = "wasm32"))]
use acacia_script_cs::hosting::{abi::ManagedHostKind, nativeaot::ManagedTestDispatchFn};

#[cfg(not(target_arch = "wasm32"))]
use super::coreclr::ManagedCoreClrRuntimeResource;

#[cfg(not(target_arch = "wasm32"))]
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Presence is separate from validation: a broken staged managed host must fail
/// discovery, rather than silently becoming a Rust-only project.
pub fn managed_test_host_loaded(world: &World) -> bool {
    let web = world
        .get_resource::<super::play::ManagedWebRuntimeResource>()
        .is_some();
    #[cfg(not(target_arch = "wasm32"))]
    {
        web || world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .is_some()
            || world
                .get_resource::<super::nativeaot::ManagedNativeRuntimeResource>()
                .is_some()
    }
    #[cfg(target_arch = "wasm32")]
    {
        web
    }
}

/// Invoke the test module in the gameplay assembly already owned by this world.
pub fn dispatch_managed_test(world: &mut World, request: &str) -> Result<String, String> {
    super::play::validate_managed_play_owner(world, "dispatch project test")?;
    #[cfg(not(target_arch = "wasm32"))]
    let dispatch = resolve_dispatch(world)?;
    let mut result = Err("managed test callback did not execute".to_owned());
    super::run_registered_script_dispatch_scope(world, |_| {
        #[cfg(not(target_arch = "wasm32"))]
        {
            result = dispatch_native(dispatch, request);
        }
        #[cfg(target_arch = "wasm32")]
        {
            result = dispatch_browser(request)
                .map_err(|error| format!("managed browser test dispatch failed: {error:?}"));
        }
    })
    .map_err(str::to_owned)?;
    result
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = globalThis, js_name = __acaciaManagedDispatchTests)]
    fn dispatch_browser(request: &str) -> Result<String, wasm_bindgen::JsValue>;
}

#[cfg(not(target_arch = "wasm32"))]
fn dispatch_native(dispatch: ManagedTestDispatchFn, request: &str) -> Result<String, String> {
    let input_len =
        i32::try_from(request.len()).map_err(|_| "managed test request is too large")?;
    // A nonempty request executes once and caches the response. Copying the
    // cached response uses a null request, never a second invocation.
    let required = unsafe { dispatch(request.as_ptr(), input_len, std::ptr::null_mut(), 0) };
    if required <= 0 || required as usize > MAX_RESPONSE_BYTES {
        return Err(format!(
            "managed test dispatch returned invalid response length {required}"
        ));
    }
    let mut bytes = vec![0; required as usize];
    let copied = unsafe { dispatch(std::ptr::null(), 0, bytes.as_mut_ptr(), required) };
    if copied != required {
        return Err(format!(
            "managed test response changed size from {required} to {copied}"
        ));
    }
    String::from_utf8(bytes).map_err(|error| format!("managed test response is not UTF-8: {error}"))
}

#[cfg(not(target_arch = "wasm32"))]

fn resolve_dispatch(world: &World) -> Result<ManagedTestDispatchFn, String> {
    if let Some(runtime) = world.get_resource::<ManagedCoreClrRuntimeResource>() {
        let (assembly, type_name, method) = match runtime.host.host_kind() {
            ManagedHostKind::Editor => (
                &runtime.engine_dll,
                "Acacia.Engine.ReloadBridge, Acacia.Engine".to_owned(),
                "DispatchTests",
            ),
            ManagedHostKind::Player => {
                let assembly = runtime
                    .entry_assembly
                    .as_ref()
                    .ok_or("packaged CoreCLR host has no entry assembly")?;
                let stem = assembly
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .ok_or("packaged CoreCLR entry assembly has no managed name")?;
                (
                    assembly,
                    format!("Acacia.Testing.GeneratedTestBootstrap, {stem}"),
                    "Dispatch",
                )
            }
        };
        // Player resolves against the exact assembly used by the production
        // bootstrap. Editor forwards into its existing collectible gameplay ALC.
        let pointer = runtime
            .host
            .runtime()
            .get_function_pointer(assembly, &type_name, method)
            .map_err(|error| format!("resolve managed test bridge: {error}"))?;
        return Ok(unsafe {
            std::mem::transmute::<*mut std::ffi::c_void, ManagedTestDispatchFn>(pointer)
        });
    }
    if let Some(runtime) = world.get_resource::<super::nativeaot::ManagedNativeRuntimeResource>() {
        #[cfg(not(target_os = "ios"))]
        return runtime
            .runtime
            .test_dispatch()
            .map_err(|error| format!("resolve NativeAOT test bootstrap: {error}"));
        #[cfg(target_os = "ios")]
        {
            let _runtime = runtime;
            // This module exists only in project-tests builds; ordinary players
            // never acquire a link dependency on the generated test export.
            extern "C" {
                fn managed_test_dispatch(
                    request: *const u8,
                    len: i32,
                    response: *mut u8,
                    capacity: i32,
                ) -> i32;
            }
            return Ok(managed_test_dispatch);
        }
    }
    Err("no supported managed test host is loaded".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaded_host_presence_does_not_hide_an_invalid_managed_session() {
        let mut world = World::new();
        assert!(!managed_test_host_loaded(&world));
        world.insert_resource(super::super::play::ManagedWebRuntimeResource);
        assert!(managed_test_host_loaded(&world));
        assert!(dispatch_managed_test(&mut world, r#"{"op":"discover"}"#).is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_dispatch_executes_once_then_copies_the_cached_utf8_response() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static INVOCATIONS: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "C" fn dispatch(
            request: *const u8,
            len: i32,
            output: *mut u8,
            capacity: i32,
        ) -> i32 {
            let response = "{\"value\":\"測試\"}".as_bytes();
            if !request.is_null() {
                assert!(len > 0);
                assert!(output.is_null());
                INVOCATIONS.fetch_add(1, Ordering::SeqCst);
            } else {
                assert_eq!(len, 0);
                assert_eq!(capacity as usize, response.len());
                unsafe {
                    std::ptr::copy_nonoverlapping(response.as_ptr(), output, response.len());
                }
            }
            response.len() as i32
        }
        assert_eq!(
            dispatch_native(dispatch, "request").unwrap(),
            "{\"value\":\"測試\"}"
        );
        assert_eq!(INVOCATIONS.load(Ordering::SeqCst), 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_dispatch_rejects_oversized_or_changed_responses() {
        unsafe extern "C" fn oversized(_: *const u8, _: i32, _: *mut u8, _: i32) -> i32 {
            MAX_RESPONSE_BYTES as i32 + 1
        }
        unsafe extern "C" fn changed(request: *const u8, _: i32, _: *mut u8, _: i32) -> i32 {
            if request.is_null() {
                4
            } else {
                3
            }
        }
        assert!(dispatch_native(oversized, "request")
            .unwrap_err()
            .contains("invalid response length"));
        assert!(dispatch_native(changed, "request")
            .unwrap_err()
            .contains("changed size"));
    }
}
