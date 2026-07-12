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

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnReferencesCollected)]
    fn js_managed_on_references_collected(entity_bits: u64, entries_ptr: u32, count: i32) -> i32;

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
                .iter_script_components()
                .map(|(_, type_id)| {
                    script_types
                        .type_name(*type_id)
                        .map(|name| (name.to_owned(), type_id.0))
                        .ok_or_else(|| {
                            RuntimeError::Web(
                                "registered browser script type has no canonical name".to_string(),
                            )
                        })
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
        .validate_canonical_registrations(
            registrations
                .iter()
                .map(|(name, type_id)| (name.as_str(), *type_id)),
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
            dispatch_batch: Some(web_managed_dispatch_batch),
            on_destroy: Some(web_managed_on_destroy),
            on_references_collected: Some(web_managed_on_references_collected),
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

/// The web host's implementation of the single batched dispatch crossing.
///
/// There is exactly ONE Rust dispatch path (the batched `dispatch_batch`
/// contract); this is the web host's implementation of it. The browser
/// managed runtime is reached through per-script JS glue exports, so the
/// two-pass loop that CoreCLR/NativeAOT hosts run in managed code runs here
/// on the Rust side of the JS boundary instead, calling the same glue imports
/// the per-script path used. The pass structure, overlay bracketing, and
/// fatal-stop semantics mirror `ScriptBridge.InvokeDispatchBatch` exactly.
unsafe extern "C" fn web_managed_dispatch_batch(
    entries: *const acacia_scripting::dispatch::ScriptBatchEntry,
    count: i32,
    phase: u32,
    delta_time: f32,
) {
    let entries = if entries.is_null() || count <= 0 {
        &[]
    } else {
        std::slice::from_raw_parts(entries, count as usize)
    };
    js_managed_begin_script_frame();
    web_dispatch_batch_passes(entries, phase, delta_time);
    js_managed_end_script_frame();
}

fn web_dispatch_batch_passes(
    entries: &[acacia_scripting::dispatch::ScriptBatchEntry],
    phase: u32,
    delta_time: f32,
) {
    use acacia_scripting::dispatch::{
        BATCH_FLAG_INVOKE, BATCH_FLAG_START, BATCH_PHASE_FIXED_UPDATE, BATCH_PHASE_LATE_UPDATE,
        BATCH_PHASE_UPDATE,
    };
    use acacia_scripting::script_commands;
    use acacia_scripting_core::script_fatal;

    // Pass 1 (Update phase only): Start unstarted scripts.
    if phase == BATCH_PHASE_UPDATE {
        for e in entries {
            if e.flags & BATCH_FLAG_START != 0 {
                script_commands::begin_script_overlay();
                js_managed_on_start(e.gc_handle, e.entity_bits);
                script_commands::end_script_overlay();
                if script_fatal::is_pending() {
                    return;
                }
            }
        }
    }

    // Pass 2: the phase callback.
    for e in entries {
        if e.flags & BATCH_FLAG_INVOKE != 0 {
            script_commands::begin_script_overlay();
            match phase {
                BATCH_PHASE_UPDATE => js_managed_on_update(e.gc_handle, e.entity_bits, delta_time),
                BATCH_PHASE_FIXED_UPDATE => {
                    js_managed_on_fixed_update(e.gc_handle, e.entity_bits, delta_time)
                }
                BATCH_PHASE_LATE_UPDATE => {
                    js_managed_on_late_update(e.gc_handle, e.entity_bits, delta_time)
                }
                _ => {}
            }
            script_commands::end_script_overlay();
            if script_fatal::is_pending() {
                return;
            }
        }
    }
}

unsafe extern "C" fn web_managed_on_destroy(gc_handle: u64, entity_bits: u64) {
    js_managed_on_destroy(gc_handle, entity_bits);
}

unsafe extern "C" fn web_managed_on_references_collected(
    entity: acacia_scripting_core::FfiEntity,
    entries: *const acacia_scripting_core::FfiScriptReferenceCollected,
    count: i32,
) -> acacia_scripting_core::StatusCode {
    match js_managed_on_references_collected(entity.0, entries as u32, count) {
        0 => acacia_scripting_core::StatusCode::Ok,
        1 => acacia_scripting_core::StatusCode::EntityDead,
        2 => acacia_scripting_core::StatusCode::ComponentNotFound,
        3 => acacia_scripting_core::StatusCode::ScriptNotFound,
        4 => acacia_scripting_core::StatusCode::InvalidArgument,
        5 => acacia_scripting_core::StatusCode::InternalError,
        6 => acacia_scripting_core::StatusCode::AlreadyExists,
        7 => acacia_scripting_core::StatusCode::MissingRequiredComponent,
        8 => acacia_scripting_core::StatusCode::PoolFull,
        9 => acacia_scripting_core::StatusCode::InvalidHandle,
        10 => acacia_scripting_core::StatusCode::DimensionMismatch,
        11 => acacia_scripting_core::StatusCode::ReferenceNotFound,
        12 => acacia_scripting_core::StatusCode::ReferenceOwnerMismatch,
        13 => acacia_scripting_core::StatusCode::ReferenceContractMismatch,
        14 => acacia_scripting_core::StatusCode::ReferenceTypeMismatch,
        15 => acacia_scripting_core::StatusCode::ReferenceLayoutMismatch,
        _ => acacia_scripting_core::StatusCode::InternalError,
    }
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
