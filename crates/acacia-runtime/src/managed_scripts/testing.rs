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
    let web = world.get_resource::<super::play::ManagedWebRuntimeResource>().is_some();
    #[cfg(not(target_arch = "wasm32"))]
    {
        web || world.get_resource::<ManagedCoreClrRuntimeResource>().is_some()
            || world
                .get_resource::<super::nativeaot::ManagedNativeRuntimeResource>()
                .is_some()
    }
    #[cfg(target_arch = "wasm32")]
    {
        web
    }
}

/// Error dispatching a project test into the world's loaded managed gameplay assembly.
#[derive(Debug, thiserror::Error)]
pub enum ManagedTestDispatchError {
    #[error("{0}")]
    InvalidPlayOwner(#[from] super::ManagedPlayOwnerError),
    #[error("no supported managed test host is loaded")]
    NoTestHostLoaded,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("packaged CoreCLR host has no entry assembly")]
    MissingEntryAssembly,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("packaged CoreCLR entry assembly has no managed name")]
    InvalidEntryAssemblyName,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("resolve managed test bridge: {0}")]
    ResolveCoreClrBridge(#[source] acacia_script_cs::hosting::runtime::ScriptingError),
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "ios")))]
    #[error("resolve NativeAOT test bootstrap: {0}")]
    ResolveNativeAotBridge(#[source] acacia_script_cs::hosting::runtime::ScriptingError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("managed test request is too large")]
    RequestTooLarge,
    #[error("managed test callback did not execute")]
    CallbackDidNotExecute,
    #[error("{0}")]
    DispatchScope(&'static str),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("managed test dispatch returned invalid response length {length}")]
    InvalidResponseLength { length: i32 },
    #[cfg(not(target_arch = "wasm32"))]
    #[error("managed test response changed size from {expected} to {actual}")]
    ResponseSizeChanged { expected: i32, actual: i32 },
    #[cfg(not(target_arch = "wasm32"))]
    #[error("managed test response is not UTF-8: {0}")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),
    #[cfg(target_arch = "wasm32")]
    #[error("managed browser test dispatch failed: {0}")]
    BrowserDispatch(String),
}

/// Invoke the test module in the gameplay assembly already owned by this world.
pub fn dispatch_managed_test(world: &mut World, request: &str) -> Result<String, ManagedTestDispatchError> {
    super::play::validate_managed_play_owner(world, "dispatch project test")
        .map_err(ManagedTestDispatchError::InvalidPlayOwner)?;
    #[cfg(not(target_arch = "wasm32"))]
    let dispatch = resolve_dispatch(world)?;
    let mut result = Err(ManagedTestDispatchError::CallbackDidNotExecute);
    super::run_registered_script_dispatch_scope(world, |world| {
        acacia_script_cs::ffi::world_ptr::cross_world(world, || {
            #[cfg(not(target_arch = "wasm32"))]
            {
                result = dispatch_native(dispatch, request);
            }
            #[cfg(target_arch = "wasm32")]
            {
                result = dispatch_browser(request)
                    .map_err(|error| ManagedTestDispatchError::BrowserDispatch(format!("{error:?}")));
            }
        });
    })
    .map_err(ManagedTestDispatchError::DispatchScope)?;
    result
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
unsafe extern "C" {
    #[wasm_bindgen(catch, js_namespace = globalThis, js_name = __acaciaManagedDispatchTests)]
    fn dispatch_browser(request: &str) -> Result<String, wasm_bindgen::JsValue>;
}

#[cfg(not(target_arch = "wasm32"))]
fn dispatch_native(dispatch: ManagedTestDispatchFn, request: &str) -> Result<String, ManagedTestDispatchError> {
    let input_len = i32::try_from(request.len()).map_err(|_| ManagedTestDispatchError::RequestTooLarge)?;
    // A nonempty request executes once and caches the response. Copying the
    // cached response uses a null request, never a second invocation.
    // SAFETY: `request` is live for `input_len` bytes, and a null response
    // with no capacity only asks for the response size.
    let required = unsafe { dispatch(request.as_ptr(), input_len, std::ptr::null_mut(), 0) };
    if required <= 0 || required as usize > MAX_RESPONSE_BYTES {
        return Err(ManagedTestDispatchError::InvalidResponseLength { length: required });
    }
    let mut bytes = vec![0; required as usize];
    // SAFETY: `bytes` holds `required` writable bytes, the capacity passed.
    let copied = unsafe { dispatch(std::ptr::null(), 0, bytes.as_mut_ptr(), required) };
    if copied != required {
        return Err(ManagedTestDispatchError::ResponseSizeChanged {
            expected: required,
            actual: copied,
        });
    }
    Ok(String::from_utf8(bytes)?)
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_dispatch(world: &World) -> Result<ManagedTestDispatchFn, ManagedTestDispatchError> {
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
                    .ok_or(ManagedTestDispatchError::MissingEntryAssembly)?;
                let stem = assembly
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .ok_or(ManagedTestDispatchError::InvalidEntryAssemblyName)?;
                (
                    assembly,
                    format!("Acacia.Testing.GeneratedTestBootstrap, {stem}"),
                    "Dispatch",
                )
            }
        };
        // Player resolves against the exact assembly used by the production
        // bootstrap. Editor forwards into its existing collectible gameplay ALC.
        // SAFETY: `ReloadBridge.DispatchTests` and the generated
        // `GeneratedTestBootstrap.Dispatch` are `UnmanagedCallersOnly` methods
        // with the `ManagedTestDispatchFn` request/response signature.
        return unsafe {
            runtime
                .host
                .runtime()
                .get_function_pointer(assembly, &type_name, method)
        }
        .map_err(ManagedTestDispatchError::ResolveCoreClrBridge);
    }
    if let Some(runtime) = world.get_resource::<super::nativeaot::ManagedNativeRuntimeResource>() {
        #[cfg(not(target_os = "ios"))]
        return runtime
            .runtime
            .test_dispatch()
            .map_err(ManagedTestDispatchError::ResolveNativeAotBridge);
        #[cfg(target_os = "ios")]
        {
            let _runtime = runtime;
            // This module exists only in project-tests builds; ordinary players
            // never acquire a link dependency on the generated test export.
            unsafe extern "C" {
                fn managed_test_dispatch(request: *const u8, len: i32, response: *mut u8, capacity: i32) -> i32;
            }
            return Ok(managed_test_dispatch);
        }
    }
    Err(ManagedTestDispatchError::NoTestHostLoaded)
}

#[cfg(test)]
#[path = "../tests/managed_scripts/testing/mod.rs"]
mod tests;
