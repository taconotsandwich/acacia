use acacia_app::App;

use crate::RuntimeError;

#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedHasScripts)]
    fn js_managed_has_scripts() -> bool;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedInit)]
    fn js_managed_init() -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDispatchPacket)]
    fn js_managed_dispatch_packet(packet_ptr: u32, packet_len: u32) -> u32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayEnter)]
    fn js_managed_play_enter(buf_ptr: u32, buf_len: i32, out_buf_ptr: u32, out_buf_len: u32)
        -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayBeginGeneration)]
    fn js_managed_play_begin_generation() -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayExit)]
    fn js_managed_play_exit() -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayBeginExit)]
    fn js_managed_play_begin_exit() -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayFree)]
    fn js_managed_play_free(ptr: u32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataLoad)]
    fn js_managed_data_load(
        asset_id_ptr: u32,
        asset_id_len: i32,
        type_id: u64,
        toml_ptr: u32,
        toml_len: i32,
    ) -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataEvict)]
    fn js_managed_data_evict(asset_id_ptr: u32, asset_id_len: i32) -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataReload)]
    fn js_managed_data_reload(
        asset_id_ptr: u32,
        asset_id_len: i32,
        toml_ptr: u32,
        toml_len: i32,
    ) -> i32;
}

pub(super) fn install_web_script_metadata(
    app: &mut App,
    field_map: &[u8],
    behavior_manifest: &[u8],
) -> Result<(), RuntimeError> {
    let resource = acacia_scripting::field_map::parse_named_field_map(field_map, behavior_manifest)
        .map_err(|err| {
            RuntimeError::Web(format!("failed to parse paired script metadata: {err}"))
        })?;
    app.world.insert_resource(resource);
    Ok(())
}

pub(super) fn validate_web_script_registrations(app: &App) -> Result<(), RuntimeError> {
    let registrations = app
        .world
        .get_resource::<acacia_scripting_core::script_type_map::ScriptTypeMap>()
        .map(|script_types| {
            script_types
                .iter_script_types()
                .map(|type_id| {
                    let name = script_types
                        .type_name(*type_id)
                        .map(str::to_owned)
                        .ok_or_else(|| {
                            RuntimeError::Web(
                                "registered browser script type has no canonical name".to_string(),
                            )
                        })?;
                    let layout_fingerprint = script_types
                        .layout_fingerprint(*type_id)
                        .ok_or_else(|| {
                            RuntimeError::Web(format!(
                                "registered browser script type {:#018x} has no woven layout fingerprint",
                                type_id.0
                            ))
                        })?;
                    Ok::<_, RuntimeError>((name, type_id.0, layout_fingerprint))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();

    let Some(field_map) = app
        .world
        .get_resource::<acacia_scripting::field_map::FieldMapResource>()
    else {
        if registrations.is_empty() {
            return Ok(());
        }
        return Err(RuntimeError::Web(
            "browser scripts registered without paired field_map.bin and behavior_manifest.json"
                .to_string(),
        ));
    };

    field_map
        .validate_runtime_registrations(
            registrations
                .iter()
                .map(|(name, type_id, fingerprint)| (name.as_str(), *type_id, *fingerprint)),
        )
        .map_err(|error| {
            RuntimeError::Web(format!(
                "browser script registrations do not match paired metadata: {error}"
            ))
        })
}

pub(super) fn init_web_managed_scripts(app: &mut App) -> Result<bool, RuntimeError> {
    if !js_managed_has_scripts() {
        return Ok(false);
    }

    let owner = crate::managed_scripts::begin_managed_play_session().map_err(RuntimeError::Web)?;
    app.world
        .insert_resource(crate::managed_scripts::ManagedPlaySessionOwner(owner));
    crate::managed_scripts::register_packaged_managed_play_shutdown(app);

    app.world
        .insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: web_managed_play_enter,
            begin_generation: web_managed_play_begin_generation,
            begin_exit: web_managed_play_begin_exit,
            exit: web_managed_play_exit,
            free: web_managed_play_free,
            apply_project_renderer: None,
        });
    app.world
        .insert_resource(crate::managed_scripts::ManagedWebRuntimeResource);

    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(&mut app.world as *mut acacia_ecs::World)
    else {
        app.world
            .remove_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>();
        app.world
            .remove_resource::<crate::managed_scripts::ManagedWebRuntimeResource>();
        crate::managed_scripts::cancel_managed_play_session_start(&mut app.world, owner);
        return Err(RuntimeError::Web(
            "failed to enter world pointer while initializing browser managed scripts".to_string(),
        ));
    };

    if let Err(error) = crate::managed_scripts::activate_managed_play_generation(&app.world) {
        drop(_world_guard);
        let cleanup = crate::managed_scripts::teardown_managed_play(&mut app.world);
        if cleanup.is_ok() {
            app.world
                .remove_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>();
            app.world
                .remove_resource::<crate::managed_scripts::ManagedWebRuntimeResource>();
        }
        return Err(RuntimeError::Web(format!(
            "failed to activate browser managed play generation: {error}{}",
            cleanup
                .err()
                .map(|cleanup_error| format!("; cleanup failed: {cleanup_error}"))
                .unwrap_or_default()
        )));
    }

    let status = js_managed_init();
    if status != 0 {
        drop(_world_guard);
        let cleanup = crate::managed_scripts::teardown_managed_play(&mut app.world);
        if cleanup.is_ok() {
            app.world
                .remove_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>();
            app.world
                .remove_resource::<crate::managed_scripts::ManagedWebRuntimeResource>();
        }
        return Err(RuntimeError::Web(format!(
            "browser managed script bootstrap failed with status {status}{}",
            cleanup
                .err()
                .map(|error| format!("; cleanup failed: {error}"))
                .unwrap_or_default()
        )));
    }

    app.world
        .insert_resource(acacia_scripting::dispatch::ScriptDispatcher {
            dispatch_packet: Some(web_managed_dispatch_packet),
        });
    app.world
        .insert_resource(acacia_scripting::data_dispatch::DataDispatcher {
            load: Some(web_managed_data_load),
            evict: Some(web_managed_data_evict),
            reload: Some(web_managed_data_reload),
        });
    drop(_world_guard);
    Ok(true)
}

unsafe extern "C" fn web_managed_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    js_managed_dispatch_packet(packet_ptr as u32, packet_len)
}

unsafe extern "C" fn web_managed_play_enter(
    buf_ptr: *const u8,
    buf_len: i32,
    out_buf_ptr: *mut *mut u8,
    out_buf_len: *mut i32,
) -> i32 {
    js_managed_play_enter(
        buf_ptr as u32,
        buf_len,
        out_buf_ptr as u32,
        out_buf_len as u32,
    )
}

unsafe extern "C" fn web_managed_play_exit() -> i32 {
    js_managed_play_exit()
}

unsafe extern "C" fn web_managed_play_begin_generation() -> i32 {
    js_managed_play_begin_generation()
}

unsafe extern "C" fn web_managed_play_begin_exit() -> i32 {
    js_managed_play_begin_exit()
}

unsafe extern "C" fn web_managed_play_free(ptr: *mut u8) {
    js_managed_play_free(ptr as u32);
}

unsafe extern "C" fn web_managed_data_load(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    type_id: u64,
    toml_ptr: *const u8,
    toml_len: i32,
) -> i32 {
    js_managed_data_load(
        asset_id_ptr as u32,
        asset_id_len,
        type_id,
        toml_ptr as u32,
        toml_len,
    )
}

unsafe extern "C" fn web_managed_data_evict(asset_id_ptr: *const u8, asset_id_len: i32) -> i32 {
    js_managed_data_evict(asset_id_ptr as u32, asset_id_len)
}

unsafe extern "C" fn web_managed_data_reload(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    toml_ptr: *const u8,
    toml_len: i32,
) -> i32 {
    js_managed_data_reload(asset_id_ptr as u32, asset_id_len, toml_ptr as u32, toml_len)
}
