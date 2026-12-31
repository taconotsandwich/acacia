use core::cell::Cell;

use acacia_animation3d::engine::{self, blend_shapes};
use acacia_animation3d::{BlendShapeError, MorphTargetData, MorphTargetRef, ScriptedMorphWeights};
use acacia_core::AssetState;
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, copy_exact, query_out_slice, utf8};
use acacia_loader::AssetServer;
use acacia_render3d::SkinnedMeshRenderer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

const FFI_ERROR_I32: i32 = i32::MIN;

/// What [`acacia_skinned_mesh_renderer_blend_shape_last_error`] answers when
/// the last call was not refused for a `BlendShapeError`.
const NO_BLEND_SHAPE_ERROR: u8 = u8::MAX;

thread_local! {
    static REFUSED: Cell<Option<BlendShapeError>> = const { Cell::new(None) };
}

/// The byte a `BlendShapeError` crosses the C ABI as: the value of the C#
/// `BlendShapeError` member of the same name.
fn error_byte(error: BlendShapeError) -> u8 {
    match error {
        BlendShapeError::DeadNode => 0,
        BlendShapeError::MissingRenderer => 1,
        BlendShapeError::MissingTargets => 2,
        BlendShapeError::UnassignedTargets => 3,
        BlendShapeError::UncatalogedTargets => 4,
        BlendShapeError::TargetsLoading => 5,
        BlendShapeError::TargetsUnreadable => 6,
        BlendShapeError::TargetsWithoutData => 7,
        BlendShapeError::UnknownShape => 8,
        BlendShapeError::IndexOutOfRange => 9,
        BlendShapeError::WeightOutOfRange => 10,
    }
}

/// The status a refused blend-shape call answers with.
fn status_of(error: BlendShapeError) -> StatusCode {
    match error {
        BlendShapeError::DeadNode => StatusCode::EntityDead,
        BlendShapeError::MissingRenderer
        | BlendShapeError::MissingTargets
        | BlendShapeError::UnassignedTargets
        | BlendShapeError::UncatalogedTargets => StatusCode::ComponentNotFound,
        BlendShapeError::TargetsLoading => StatusCode::NotReady,
        BlendShapeError::TargetsUnreadable | BlendShapeError::TargetsWithoutData => StatusCode::InternalError,
        BlendShapeError::UnknownShape | BlendShapeError::IndexOutOfRange | BlendShapeError::WeightOutOfRange => {
            StatusCode::InvalidArgument
        }
    }
}

/// Record why a call is refused, in the text a Rust script reads, and answer
/// its status.
fn refuse(error: BlendShapeError) -> StatusCode {
    refuse_with(error, &error.to_string())
}

/// [`refuse`] with `text` as the recorded message.
fn refuse_with(error: BlendShapeError, text: &str) -> StatusCode {
    REFUSED.set(Some(error));
    set_last_error(text);
    status_of(error)
}

fn require_blend_shape_entity(world: &World, entity: acacia_core::Entity) -> Result<(), StatusCode> {
    blend_shapes::check_node(
        world.is_alive(entity),
        world.get_component::<SkinnedMeshRenderer>(entity).is_some(),
        world.get_component::<MorphTargetRef>(entity).is_some(),
    )
    .map_err(refuse)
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

/// How far the node's morph target asset has got. An asset nothing has
/// requested and the asset server cannot load reads `Missing`, as the asset
/// handle of a Rust script reads it, not as a load yet to start.
fn morph_target_state(world: &World, entity: acacia_core::Entity) -> AssetState {
    let Some(morph_ref) = world.get_component::<MorphTargetRef>(entity) else {
        return AssetState::Missing;
    };
    let state = morph_ref.morphs.state();
    if state == AssetState::NotLoaded && !can_load_morph_targets(world, morph_ref.morphs.id()) {
        AssetState::Missing
    } else {
        state
    }
}

/// Whether the asset server holds `morph_id` or has a catalog entry to load
/// it from.
fn can_load_morph_targets(world: &World, morph_id: acacia_core::AssetId) -> bool {
    world.get_resource::<AssetServer>().is_some_and(|server| {
        server.get_handle::<MorphTargetData>(morph_id).is_some() || server.has_catalog_entry(morph_id)
    })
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

/// Classify a morph asset that has no payload, and record why:
/// `blend_shapes::unready_error` holds the rule. A failed load adds the
/// loader's own message to the recorded error.
fn morph_unready_status(world: &World, entity: acacia_core::Entity) -> StatusCode {
    let assigned = morph_target_id(world, entity) != acacia_core::AssetId::NIL;
    let error = blend_shapes::unready_error(assigned, morph_target_state(world, entity));
    let detail = (error == BlendShapeError::TargetsUnreadable)
        .then(|| {
            world
                .get_component::<MorphTargetRef>(entity)
                .and_then(|morph_ref| acacia_loader::engine::handle_error(&morph_ref.morphs))
        })
        .flatten();
    match detail {
        Some(detail) => refuse_with(error, &format!("{error}: {detail}")),
        None => refuse(error),
    }
}

/// Report how far the entity's blend shape asset has got, kicking the load the
/// same way the payload queries do. An unassigned asset reads as `Missing`.
/// Records no error: this is the poll managed code uses to wait out a load.
fn blend_shape_load_state(world: &mut World, entity: acacia_core::Entity) -> Result<AssetState, StatusCode> {
    require_blend_shape_entity(world, entity)?;
    let assigned = morph_target_id(world, entity) != acacia_core::AssetId::NIL;
    if assigned {
        let _ = resolve_morph_payload(world, entity);
    }
    Ok(blend_shapes::load_state(assigned, morph_target_state(world, entity)))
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

/// Reject a blend shape name the loaded asset does not declare, by
/// `blend_shapes::check_known_shape`.
fn require_known_blend_shape(world: &mut World, entity: acacia_core::Entity, name: &str) -> Result<(), StatusCode> {
    let morphs = resolve_morph_payload(world, entity);
    blend_shapes::check_known_shape(morphs.as_deref(), name).map_err(refuse)
}

/// Read back a scripted weight, or the status explaining why the name cannot
/// have one. A name the script has not set reads as zero, including every name
/// while the asset is still loading.
fn blend_shape_weight_on_world(world: &mut World, entity: acacia_core::Entity, name: &str) -> Result<f32, StatusCode> {
    require_blend_shape_entity(world, entity)?;
    require_known_blend_shape(world, entity, name)?;
    Ok(blend_shapes::scripted_weight(
        world.get_component::<ScriptedMorphWeights>(entity).as_deref(),
        name,
    ))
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
    let weight = match blend_shapes::check_weight(weight) {
        Ok(weight) => weight,
        Err(error) => return refuse(error),
    };
    if let Err(status) = require_known_blend_shape(world, entity, name) {
        return status;
    }
    if let Some(mut weights) = world.get_component_mut::<ScriptedMorphWeights>(entity) {
        weights.set_weight(name, weight);
    }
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
        REFUSED.set(None);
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
        REFUSED.set(None);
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
        REFUSED.set(None);
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if let Err(status) = require_blend_shape_entity(world, e) {
                return status;
            }
            if let Some(mut weights) = world.get_component_mut::<ScriptedMorphWeights>(e) {
                blend_shapes::clear_scripted_weights(&mut weights);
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
        REFUSED.set(None);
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
        REFUSED.set(None);
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            let morphs = match loaded_morph_targets(world, e) {
                Ok(morphs) => morphs,
                Err(status) => return status,
            };
            out_count.write(blend_shapes::shape_count(&morphs));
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
        REFUSED.set(None);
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
            let Some(name) = blend_shapes::shape_name(&morphs, index) else {
                return 0;
            };
            let copied = copy_exact(out, name.as_bytes());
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
        REFUSED.set(None);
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
            let index = blend_shapes::find_shape(&morphs, name)
                .and_then(|index| i32::try_from(index).ok())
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
        REFUSED.set(None);
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            let morphs = match loaded_morph_targets(world, e) {
                Ok(morphs) => morphs,
                Err(status) => return status,
            };
            let name = match blend_shapes::check_shape_index(&morphs, index) {
                Ok(name) => name.to_owned(),
                Err(error) => return refuse(error),
            };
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
        REFUSED.set(None);
        if out_weight.is_null() {
            return report("out_weight", ArgError::Null { len: None });
        }
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            let morphs = match loaded_morph_targets(world, e) {
                Ok(morphs) => morphs,
                Err(status) => return status,
            };
            let name = match blend_shapes::check_shape_index(&morphs, index) {
                Ok(name) => name,
                Err(error) => return refuse(error),
            };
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

/// The `BlendShapeError` for which the last blend-shape call on this thread
/// was refused, as the value of the C# member of the same name. 255 when that
/// call succeeded or failed for another reason. Reading it does not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_blend_shape_last_error() -> u8 {
    acacia_ffi_abi::guard_or(
        || NO_BLEND_SHAPE_ERROR,
        || REFUSED.get().map_or(NO_BLEND_SHAPE_ERROR, error_byte),
    )
}

mod bindings;
pub use bindings::{
    acacia_skinned_mesh_renderer_get_morph_binding_weight, acacia_skinned_mesh_renderer_set_morph_binding_weight,
};

#[cfg(test)]
#[path = "tests/blend_shapes/mod.rs"]
mod tests;
