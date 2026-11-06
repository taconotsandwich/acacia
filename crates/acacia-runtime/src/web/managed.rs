use acacia_app::App;

use crate::RuntimeError;

#[wasm_bindgen::prelude::wasm_bindgen]
unsafe extern "C" {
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
        payload_ptr: u32,
        payload_len: i32,
    ) -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataEvict)]
    fn js_managed_data_evict(asset_id_ptr: u32, asset_id_len: i32) -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataReload)]
    fn js_managed_data_reload(
        asset_id_ptr: u32,
        asset_id_len: i32,
        payload_ptr: u32,
        payload_len: i32,
    ) -> i32;
}

pub(super) fn install_web_script_metadata(
    app: &mut App,
    field_map: &[u8],
    behavior_manifest: &[u8],
) -> Result<(), RuntimeError> {
    let resource = acacia_script_cs::field_map::parse_named_field_map(field_map, behavior_manifest)
        .map_err(|err| {
            RuntimeError::Web(format!("failed to parse paired script metadata: {err}"))
        })?;
    let mut reference_fields = app
        .world
        .get_resource::<acacia_scripting_core::ScriptReferenceFieldRegistry>()
        .as_deref()
        .cloned()
        .unwrap_or_default();
    acacia_scripting_core::field_map::replace_script_reference_fields(
        &mut reference_fields,
        app.world
            .get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
            .as_deref(),
        &resource,
    )
    .map_err(|error| {
        RuntimeError::Web(format!(
            "failed to install paired script reference metadata: {error}"
        ))
    })?;
    app.world.insert_resource(reference_fields);
    app.world.insert_resource(resource);
    Ok(())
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
        .insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
            enter: web_managed_play_enter,
            begin_generation: web_managed_play_begin_generation,
            begin_exit: web_managed_play_begin_exit,
            exit: web_managed_play_exit,
            free: web_managed_play_free,
        });
    app.world
        .insert_resource(crate::managed_scripts::ManagedWebRuntimeResource);

    let Some(_world_guard) =
        acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut app.world as *mut acacia_ecs::World)
    else {
        app.world
            .remove_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>();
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
                .remove_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>();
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
                .remove_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>();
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
        .insert_resource(acacia_script_cs::dispatch::ScriptDispatcher {
            dispatch_packet: Some(web_managed_dispatch_packet),
        });
    app.world
        .insert_resource(acacia_script_cs::data_dispatch::DataDispatcher {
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
    payload_ptr: *const u8,
    payload_len: i32,
) -> i32 {
    js_managed_data_load(
        asset_id_ptr as u32,
        asset_id_len,
        type_id,
        payload_ptr as u32,
        payload_len,
    )
}

unsafe extern "C" fn web_managed_data_evict(asset_id_ptr: *const u8, asset_id_len: i32) -> i32 {
    js_managed_data_evict(asset_id_ptr as u32, asset_id_len)
}

unsafe extern "C" fn web_managed_data_reload(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    payload_ptr: *const u8,
    payload_len: i32,
) -> i32 {
    js_managed_data_reload(
        asset_id_ptr as u32,
        asset_id_len,
        payload_ptr as u32,
        payload_len,
    )
}
