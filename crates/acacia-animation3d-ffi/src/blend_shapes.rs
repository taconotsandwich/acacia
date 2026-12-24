use acacia_animation3d::{MorphTargetData, MorphTargetRef, ScriptedMorphWeights, engine};
use acacia_core::AssetState;
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, copy_exact, query_out_slice, utf8};
use acacia_loader::AssetServer;
use acacia_render3d::SkinnedMeshRenderer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

const FFI_ERROR_I32: i32 = i32::MIN;

fn require_blend_shape_entity(world: &World, entity: acacia_core::Entity) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if world.get_component::<SkinnedMeshRenderer>(entity).is_none() {
        set_last_error("entity has no SkinnedMeshRenderer");
        return Err(StatusCode::ComponentNotFound);
    }
    if world.get_component::<MorphTargetRef>(entity).is_none() {
        set_last_error("entity has no blend shape target data");
        return Err(StatusCode::ComponentNotFound);
    }
    Ok(())
}

fn morph_target_id(world: &World, entity: acacia_core::Entity) -> acacia_core::AssetId {
    world
        .get_component::<MorphTargetRef>(entity)
        .map(|morph_ref| morph_ref.morphs.id())
        .unwrap_or(acacia_core::AssetId::NIL)
}

fn morph_target_payload(world: &World, entity: acacia_core::Entity) -> Option<std::sync::Arc<MorphTargetData>> {
    world
        .get_component::<MorphTargetRef>(entity)
        .and_then(|morph_ref| morph_ref.morphs.get())
}

fn morph_target_state(world: &World, entity: acacia_core::Entity) -> AssetState {
    world
        .get_component::<MorphTargetRef>(entity)
        .map(|morph_ref| morph_ref.morphs.state())
        .unwrap_or(AssetState::Missing)
}

/// Adopt the asset server's handle for `morph_id`, starting the catalog load
/// when nothing has requested the asset yet.
fn start_morph_target_load(world: &mut World, entity: acacia_core::Entity, morph_id: acacia_core::AssetId) {
    let replacement = world.get_resource::<AssetServer>().and_then(|server| {
        server.get_handle::<MorphTargetData>(morph_id).or_else(|| {
            server
                .has_catalog_entry(morph_id)
                .then(|| server.load::<MorphTargetData>(morph_id))
        })
    });
    if let Some(handle) = replacement
        && let Some(mut morph_ref) = world.get_component_mut::<MorphTargetRef>(entity)
    {
        morph_ref.morphs = handle;
    }
}

/// Resolve the entity's morph payload, starting the catalog load when nothing
/// has requested the asset yet.
///
/// `None` records no error, only that the payload is not in hand; callers that
/// need it ask [`morph_unready_status`] to classify the miss.
fn resolve_morph_payload(world: &mut World, entity: acacia_core::Entity) -> Option<std::sync::Arc<MorphTargetData>> {
    if let Some(morphs) = morph_target_payload(world, entity) {
        return Some(morphs);
    }
    let morph_id = morph_target_id(world, entity);
    if morph_id == acacia_core::AssetId::NIL {
        return None;
    }
    start_morph_target_load(world, entity, morph_id);
    morph_target_payload(world, entity)
}

/// Classify a morph asset that has no payload, and record why.
///
/// A load still in flight is the ordinary first-frame state, not a failure:
/// `Start()` runs in `Phase::Update` while morph synchronisation resolves the
/// handle later, in `Phase::PreRender`. Reporting that as an internal error
/// made a normal startup look broken, so it is `NotReady` and the caller simply
/// asks again next frame. Only a load that genuinely failed is an internal
/// error.
fn morph_unready_status(world: &World, entity: acacia_core::Entity) -> StatusCode {
    if morph_target_id(world, entity) == acacia_core::AssetId::NIL {
        set_last_error("blend shape target asset is not assigned");
        return StatusCode::ComponentNotFound;
    }
    match morph_target_state(world, entity) {
        AssetState::NotLoaded | AssetState::Loading => {
            set_last_error("blend shape target asset is still loading; retry on a later frame");
            StatusCode::NotReady
        }
        AssetState::Failed => {
            let detail = world
                .get_component::<MorphTargetRef>(entity)
                .and_then(|morph_ref| acacia_loader::engine::handle_error(&morph_ref.morphs))
                .map(|error| error.to_string());
            match detail {
                Some(detail) => set_last_error(&format!("blend shape target asset failed to load: {detail}")),
                None => set_last_error("blend shape target asset failed to load"),
            }
            StatusCode::InternalError
        }
        AssetState::Missing => {
            set_last_error("blend shape target asset is not in the asset catalog");
            StatusCode::ComponentNotFound
        }
        AssetState::Loaded => {
            set_last_error("blend shape target asset reports loaded but carries no data");
            StatusCode::InternalError
        }
    }
}

/// Report how far the entity's blend shape asset has got, kicking the load the
/// same way the payload queries do. An unassigned asset reads as `Missing`.
/// Records no error: this is the poll managed code uses to wait out a load.
fn blend_shape_load_state(world: &mut World, entity: acacia_core::Entity) -> Result<AssetState, StatusCode> {
    require_blend_shape_entity(world, entity)?;
    if morph_target_id(world, entity) == acacia_core::AssetId::NIL {
        return Ok(AssetState::Missing);
    }
    let _ = resolve_morph_payload(world, entity);
    Ok(morph_target_state(world, entity))
}

/// The entity's morph payload, or the status explaining why it is absent.
fn loaded_morph_targets(
    world: &mut World,
    entity: acacia_core::Entity,
) -> Result<std::sync::Arc<MorphTargetData>, StatusCode> {
    require_blend_shape_entity(world, entity)?;
    match resolve_morph_payload(world, entity) {
        Some(morphs) => Ok(morphs),
        None => Err(morph_unready_status(world, entity)),
    }
}

/// Reject a blend shape name the loaded asset does not declare.
///
/// While the asset is unresolved every name is accepted: scripts routinely pose
/// a mesh from `Start()`, frames before the morph asset lands, and there is
/// nothing to check the name against yet. Once it is loaded a name that matches
/// no target is a typo, and accepting one under a success status is what let
/// `SetBlendShapeWeight("vrc.v_a")` against a `"vrc.v_aa"` target do nothing,
/// forever, without a word.
fn require_known_blend_shape(world: &mut World, entity: acacia_core::Entity, name: &str) -> Result<(), StatusCode> {
    let Some(morphs) = resolve_morph_payload(world, entity) else {
        return Ok(());
    };
    if engine::morph_target_data_targets(&morphs)
        .iter()
        .any(|target| target.name == name)
    {
        return Ok(());
    }
    set_last_error(&format!("mesh has no blend shape target named '{name}'"));
    Err(StatusCode::InvalidArgument)
}

/// Store a weight in the entity's scripted layer, creating it when this is the
/// first weight a script has set.
///
/// The scripted layer is deliberately not `MorphWeights`: animation clears and
/// refills that component every frame for any entity it drives, so a weight
/// written there would never reach the renderer.
fn write_scripted_weight(world: &mut World, entity: acacia_core::Entity, name: &str, weight: f32) {
    if let Some(mut weights) = world.get_component_mut::<ScriptedMorphWeights>(entity) {
        weights.set_weight(name, weight);
    } else {
        let mut weights = ScriptedMorphWeights::default();
        weights.set_weight(name, weight);
        world.add_component(entity, weights);
    }
}

/// Read back a scripted weight, or the status explaining why the name cannot
/// have one. A name the script has not set reads as zero, including every name
/// while the asset is still loading.
fn blend_shape_weight_on_world(world: &mut World, entity: acacia_core::Entity, name: &str) -> Result<f32, StatusCode> {
    require_blend_shape_entity(world, entity)?;
    require_known_blend_shape(world, entity, name)?;
    Ok(world
        .get_component::<ScriptedMorphWeights>(entity)
        .and_then(|weights| weights.get_weight(name))
        .unwrap_or(0.0))
}

fn set_blend_shape_weight_on_world(
    world: &mut World,
    entity: acacia_core::Entity,
    name: &str,
    weight: f32,
) -> StatusCode {
    if let Err(status) = require_blend_shape_entity(world, entity) {
        return status;
    }
    if !weight.is_finite() || !(0.0..=1.0).contains(&weight) {
        set_last_error("blend shape weight must be finite and in [0, 1]");
        return StatusCode::InvalidArgument;
    }
    if let Err(status) = require_known_blend_shape(world, entity, name) {
        return status;
    }
    write_scripted_weight(world, entity, name, weight);
    StatusCode::Ok
}

/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_blend_shape_weight(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    weight: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            set_blend_shape_weight_on_world(world, e, name, weight)
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_weight(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_weight: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_weight.is_null() {
            return report("out_weight", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            match blend_shape_weight_on_world(world, e, name) {
                Ok(weight) => {
                    out_weight.write(weight);
                    StatusCode::Ok
                }
                Err(status) => status,
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_clear_blend_shape_weights(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if let Err(status) = require_blend_shape_entity(world, e) {
                return status;
            }
            if let Some(mut weights) = world.get_component_mut::<ScriptedMorphWeights>(e) {
                weights.weights.clear();
            }
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_state(
    entity: FfiEntity,
    out_state: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_state.is_null() {
            return report("out_state", ArgError::Null { len: None });
        }
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            let state = match blend_shape_load_state(world, e) {
                Ok(state) => state,
                Err(status) => return status,
            };
            out_state.write(state as u8);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_count(
    entity: FfiEntity,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            let morphs = match loaded_morph_targets(world, e) {
                Ok(morphs) => morphs,
                Err(status) => return status,
            };
            out_count.write(engine::morph_target_data_targets(&morphs).len().min(u32::MAX as usize) as u32);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// # Safety
///
/// `out_buf` points to `out_len` writable bytes, or is null for a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_name(
    entity: FfiEntity,
    index: u32,
    out_buf: *mut u8,
    out_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `out_len` writable bytes, or null to query the size.
        let out = match unsafe { query_out_slice(out_buf, out_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return FFI_ERROR_I32;
            }
        };
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            let morphs = match loaded_morph_targets(world, e) {
                Ok(morphs) => morphs,
                Err(_) => return FFI_ERROR_I32,
            };
            let Some(target) = engine::morph_target_data_targets(&morphs).get(index as usize) else {
                return 0;
            };
            let copied = copy_exact(out, target.name.as_bytes());
            if copied.is_complete() {
                copied.required as i32
            } else {
                -(copied.required as i32)
            }
        }) {
            Some(len) => len,
            None => {
                set_last_error("no world pointer set");
                FFI_ERROR_I32
            }
        }
    })
}

/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_find_blend_shape(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_index: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_index.is_null() {
            return report("out_index", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            let morphs = match loaded_morph_targets(world, e) {
                Ok(morphs) => morphs,
                Err(status) => return status,
            };
            let index = engine::morph_target_data_targets(&morphs)
                .iter()
                .position(|target| target.name == name)
                .map(|index| index as i32)
                .unwrap_or(-1);
            out_index.write(index);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_set_blend_shape_weight_index(
    entity: FfiEntity,
    index: u32,
    weight: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            let morphs = match loaded_morph_targets(world, e) {
                Ok(morphs) => morphs,
                Err(status) => return status,
            };
            let Some(target) = engine::morph_target_data_targets(&morphs).get(index as usize) else {
                set_last_error("blend shape index is out of range");
                return StatusCode::InvalidArgument;
            };
            let name = target.name.clone();
            set_blend_shape_weight_on_world(world, e, &name, weight)
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_weight_index(
    entity: FfiEntity,
    index: u32,
    out_weight: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_weight.is_null() {
            return report("out_weight", ArgError::Null { len: None });
        }
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            let morphs = match loaded_morph_targets(world, e) {
                Ok(morphs) => morphs,
                Err(status) => return status,
            };
            let Some(target) = engine::morph_target_data_targets(&morphs).get(index as usize) else {
                set_last_error("blend shape index is out of range");
                return StatusCode::InvalidArgument;
            };
            match blend_shape_weight_on_world(world, e, &target.name) {
                Ok(weight) => {
                    out_weight.write(weight);
                    StatusCode::Ok
                }
                Err(status) => status,
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

mod bindings;
pub use bindings::{
    acacia_skinned_mesh_renderer_get_morph_binding_weight, acacia_skinned_mesh_renderer_set_morph_binding_weight,
};

#[cfg(test)]
#[path = "tests/blend_shapes/mod.rs"]
mod tests;
