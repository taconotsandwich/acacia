use acacia_app::App;

use crate::RuntimeError;

#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedHasScripts)]
    fn js_managed_has_scripts() -> bool;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedInit)]
    fn js_managed_init() -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnAwake)]
    fn js_managed_on_awake(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedBeginScriptFrame)]
    fn js_managed_begin_script_frame();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedEndScriptFrame)]
    fn js_managed_end_script_frame();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnEnable)]
    fn js_managed_on_enable(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnDisable)]
    fn js_managed_on_disable(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnStart)]
    fn js_managed_on_start(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnUpdate)]
    fn js_managed_on_update(gc_handle: u64, entity_bits: u64, delta_time: f32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnFixedUpdate)]
    fn js_managed_on_fixed_update(gc_handle: u64, entity_bits: u64, fixed_delta_time: f32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnLateUpdate)]
    fn js_managed_on_late_update(gc_handle: u64, entity_bits: u64, delta_time: f32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnDestroy)]
    fn js_managed_on_destroy(gc_handle: u64, entity_bits: u64);

    #[cfg(feature = "acacia-physics3d")]
    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnCollision3D)]
    fn js_managed_on_collision_3d(
        gc_handle: u64,
        entity_bits: u64,
        other_entity_bits: u64,
        kind: u8,
        contacts_ptr: u32,
        contacts_len: i32,
        total_impulse: f32,
    );

    #[cfg(feature = "acacia-physics3d")]
    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnTrigger3D)]
    fn js_managed_on_trigger_3d(gc_handle: u64, entity_bits: u64, other_entity_bits: u64, kind: u8);

    #[cfg(feature = "acacia-physics2d")]
    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnCollision2D)]
    fn js_managed_on_collision_2d(
        gc_handle: u64,
        entity_bits: u64,
        other_entity_bits: u64,
        kind: u8,
        contacts_ptr: u32,
        contacts_len: i32,
        total_normal_impulse: f32,
        total_tangent_impulse: f32,
    );

    #[cfg(feature = "acacia-physics2d")]
    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnTrigger2D)]
    fn js_managed_on_trigger_2d(gc_handle: u64, entity_bits: u64, other_entity_bits: u64, kind: u8);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedSyncFromEcs)]
    fn js_managed_sync_from_ecs(gc_handle: u64, blob_ptr: u32, blob_size: u32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedSyncToEcs)]
    fn js_managed_sync_to_ecs(gc_handle: u64, blob_ptr: u32, blob_size: u32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedSwapEvents)]
    fn js_managed_swap_events();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayEnter)]
    fn js_managed_play_enter(buf_ptr: u32, buf_len: i32, out_buf_ptr: u32, out_buf_len: u32)
        -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayExit)]
    fn js_managed_play_exit();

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

pub(super) fn install_web_field_map(app: &mut App, data: &[u8]) -> Result<(), RuntimeError> {
    let entries = acacia_scripting::field_map::parse_field_map(data).map_err(|err| {
        RuntimeError::Web(format!("failed to parse scripts/field_map.bin: {err}"))
    })?;
    app.world
        .insert_resource(acacia_scripting::field_map::FieldMapResource::from_entries(
            entries,
        ));
    Ok(())
}

pub(super) fn init_web_managed_scripts(app: &mut App) -> Result<bool, RuntimeError> {
    if !js_managed_has_scripts() {
        return Ok(false);
    }

    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(&mut app.world as *mut acacia_ecs::World)
    else {
        return Err(RuntimeError::Web(
            "failed to enter world pointer while initializing browser managed scripts".to_string(),
        ));
    };

    let status = js_managed_init();
    if status != 0 {
        return Err(RuntimeError::Web(format!(
            "browser managed script bootstrap failed with status {status}"
        )));
    }

    app.world
        .insert_resource(acacia_scripting::dispatch::ScriptDispatcher {
            on_start: Some(web_managed_on_start),
            on_update: Some(web_managed_on_update),
            on_fixed_update: Some(web_managed_on_fixed_update),
            on_late_update: Some(web_managed_on_late_update),
            on_destroy: Some(web_managed_on_destroy),
            on_awake: Some(web_managed_on_awake),
            begin_script_frame: Some(web_managed_begin_script_frame),
            end_script_frame: Some(web_managed_end_script_frame),
            on_enable: Some(web_managed_on_enable),
            on_disable: Some(web_managed_on_disable),
            #[cfg(feature = "acacia-physics3d")]
            on_collision_3d: Some(web_managed_on_collision_3d),
            #[cfg(not(feature = "acacia-physics3d"))]
            on_collision_3d: None,
            #[cfg(feature = "acacia-physics3d")]
            on_trigger_3d: Some(web_managed_on_trigger_3d),
            #[cfg(not(feature = "acacia-physics3d"))]
            on_trigger_3d: None,
            #[cfg(feature = "acacia-physics2d")]
            on_collision_2d: Some(web_managed_on_collision_2d),
            #[cfg(not(feature = "acacia-physics2d"))]
            on_collision_2d: None,
            #[cfg(feature = "acacia-physics2d")]
            on_trigger_2d: Some(web_managed_on_trigger_2d),
            #[cfg(not(feature = "acacia-physics2d"))]
            on_trigger_2d: None,
            on_sync_from_ecs: Some(web_managed_sync_from_ecs),
            on_sync_to_ecs: Some(web_managed_sync_to_ecs),
            swap_events: Some(web_managed_swap_events),
        });
    app.world
        .insert_resource(acacia_scripting::data_dispatch::DataDispatcher {
            load: Some(web_managed_data_load),
            evict: Some(web_managed_data_evict),
            reload: Some(web_managed_data_reload),
        });
    app.world
        .insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: web_managed_play_enter,
            exit: Some(web_managed_play_exit),
            free: web_managed_play_free,
            // The browser managed host has no additive renderer-merge entry; the
            // authored renderer asset is applied only on the native boot path.
            apply_project_renderer: None,
        });
    Ok(true)
}

unsafe extern "C" fn web_managed_on_awake(gc_handle: u64, entity_bits: u64) {
    js_managed_on_awake(gc_handle, entity_bits);
}

unsafe extern "C" fn web_managed_begin_script_frame() {
    js_managed_begin_script_frame();
}

unsafe extern "C" fn web_managed_end_script_frame() {
    js_managed_end_script_frame();
}

unsafe extern "C" fn web_managed_on_enable(gc_handle: u64, entity_bits: u64) {
    js_managed_on_enable(gc_handle, entity_bits);
}

unsafe extern "C" fn web_managed_on_disable(gc_handle: u64, entity_bits: u64) {
    js_managed_on_disable(gc_handle, entity_bits);
}

unsafe extern "C" fn web_managed_on_start(gc_handle: u64, entity_bits: u64) {
    js_managed_on_start(gc_handle, entity_bits);
}

unsafe extern "C" fn web_managed_on_update(gc_handle: u64, entity_bits: u64, delta_time: f32) {
    js_managed_on_update(gc_handle, entity_bits, delta_time);
}

unsafe extern "C" fn web_managed_on_fixed_update(
    gc_handle: u64,
    entity_bits: u64,
    fixed_delta_time: f32,
) {
    js_managed_on_fixed_update(gc_handle, entity_bits, fixed_delta_time);
}

unsafe extern "C" fn web_managed_on_late_update(gc_handle: u64, entity_bits: u64, delta_time: f32) {
    js_managed_on_late_update(gc_handle, entity_bits, delta_time);
}

unsafe extern "C" fn web_managed_on_destroy(gc_handle: u64, entity_bits: u64) {
    js_managed_on_destroy(gc_handle, entity_bits);
}

#[cfg(feature = "acacia-physics3d")]
unsafe extern "C" fn web_managed_on_collision_3d(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
    contacts_ptr: *const u8,
    contacts_len: i32,
    total_impulse: f32,
) {
    js_managed_on_collision_3d(
        gc_handle,
        entity_bits,
        other_entity_bits,
        kind,
        contacts_ptr as u32,
        contacts_len,
        total_impulse,
    );
}

#[cfg(feature = "acacia-physics3d")]
unsafe extern "C" fn web_managed_on_trigger_3d(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
) {
    js_managed_on_trigger_3d(gc_handle, entity_bits, other_entity_bits, kind);
}

#[cfg(feature = "acacia-physics2d")]
unsafe extern "C" fn web_managed_on_collision_2d(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
    contacts_ptr: *const u8,
    contacts_len: i32,
    total_normal_impulse: f32,
    total_tangent_impulse: f32,
) {
    js_managed_on_collision_2d(
        gc_handle,
        entity_bits,
        other_entity_bits,
        kind,
        contacts_ptr as u32,
        contacts_len,
        total_normal_impulse,
        total_tangent_impulse,
    );
}

#[cfg(feature = "acacia-physics2d")]
unsafe extern "C" fn web_managed_on_trigger_2d(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
) {
    js_managed_on_trigger_2d(gc_handle, entity_bits, other_entity_bits, kind);
}

unsafe extern "C" fn web_managed_sync_from_ecs(
    gc_handle: u64,
    blob_ptr: *const u8,
    blob_size: u32,
) {
    js_managed_sync_from_ecs(gc_handle, blob_ptr as u32, blob_size);
}

unsafe extern "C" fn web_managed_sync_to_ecs(gc_handle: u64, blob_ptr: *mut u8, blob_size: u32) {
    js_managed_sync_to_ecs(gc_handle, blob_ptr as u32, blob_size);
}

unsafe extern "C" fn web_managed_swap_events() {
    js_managed_swap_events();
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

unsafe extern "C" fn web_managed_play_exit() {
    js_managed_play_exit();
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
