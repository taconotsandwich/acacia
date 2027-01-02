//! C ABI exports for `SkeletonShadowCaster`, `SocketAttachment2D`,
//! `TransformAnimationTarget2D`, `SkeletonCollider`, and `RagdollMapping2D`.

use acacia_animation_core::RagdollPhase;
use acacia_animation2d::{
    RagdollBoneEntry2D, RagdollMapping2D, RagdollMode2D, SkeletonCollider, SkeletonShadowCaster, SocketAttachment2D,
    TransformAnimationTarget2D, engine,
};
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_scripting_core::checked_write::{read_component_with, write_component};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};
use glam::Vec2;

use crate::ffi_helpers::{invalid_argument, parse_bool_byte, read_utf8_arg, write_utf8_out};

const SHADOW_OVERLAY: &str = "acacia.animation2d.skeleton_shadow_caster";
const MISSING_SHADOW: &str = "entity has no SkeletonShadowCaster";

const SOCKET_OVERLAY: &str = "acacia.animation2d.socket_attachment2d";
const MISSING_SOCKET: &str = "entity has no SocketAttachment2D";

const TARGET_OVERLAY: &str = "acacia.animation2d.transform_animation_target2d";
const MISSING_TARGET: &str = "entity has no TransformAnimationTarget2D";

const COLLIDER_OVERLAY: &str = "acacia.animation2d.skeleton_collider";
const MISSING_COLLIDER: &str = "entity has no SkeletonCollider";

const RAGDOLL_OVERLAY: &str = "acacia.animation2d.ragdoll_mapping2d";
const MISSING_RAGDOLL: &str = "entity has no RagdollMapping2D";

const MAX_RAGDOLL_BONES: usize = 256;

// ---------------------------------------------------------------------------
// SkeletonShadowCaster
// ---------------------------------------------------------------------------

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton_shadow_caster_get_source_slot(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_component_with(
            Entity::from(entity),
            SHADOW_OVERLAY,
            MISSING_SHADOW,
            |caster: &SkeletonShadowCaster| {
                // SAFETY: Caller upholds `out_ptr` having `out_cap` writable bytes.
                unsafe { write_utf8_out(caster.source_slot().unwrap_or(""), out_ptr, out_cap, out_len) }
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton_shadow_caster_set_source_slot(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let slot = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(s) => (!s.is_empty()).then(|| s.to_owned()),
            Err(status) => return status,
        };
        write_component::<SkeletonShadowCaster, Option<String>, &'static str>(
            Entity::from(entity),
            SHADOW_OVERLAY,
            MISSING_SHADOW,
            |_| Ok(slot),
            |caster, slot| engine::apply_skeleton_shadow_caster_source_slot(caster, slot.as_deref()),
        )
    })
}

// ---------------------------------------------------------------------------
// SocketAttachment2D
// ---------------------------------------------------------------------------

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_socket_attachment2d_get_source(
    entity: FfiEntity,
    out_has: Out<'_, u8>,
    out_source: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() || out_source.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |socket: &SocketAttachment2D| {
                match socket.source() {
                    Some(src) => {
                        out_has.write(1);
                        out_source.write(FfiEntity::from(src));
                    }
                    None => {
                        out_has.write(0);
                        out_source.write(FfiEntity::from(Entity::PLACEHOLDER));
                    }
                }
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_socket_attachment2d_set_source(
    entity: FfiEntity,
    has_source: u8,
    source: FfiEntity,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let has_source = match parse_bool_byte(has_source, "has_source") {
            Ok(v) => v,
            Err(status) => return status,
        };
        let source = has_source.then(|| Entity::from(source));
        write_component::<SocketAttachment2D, Option<Entity>, &'static str>(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |_| Ok(source),
            engine::apply_socket_attachment_2d_source,
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_socket_attachment2d_get_bone_name(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_component_with(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |socket: &SocketAttachment2D| {
                // SAFETY: Caller upholds `out_ptr` having `out_cap` writable bytes.
                unsafe { write_utf8_out(socket.bone_name(), out_ptr, out_cap, out_len) }
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_socket_attachment2d_set_bone_name(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(s) => s.to_owned(),
            Err(status) => return status,
        };
        write_component::<SocketAttachment2D, String, &'static str>(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |_| Ok(name),
            engine::apply_socket_attachment_2d_bone_name,
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_socket_attachment2d_get_slot_name(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_component_with(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |socket: &SocketAttachment2D| {
                // SAFETY: Caller upholds `out_ptr` having `out_cap` writable bytes.
                unsafe { write_utf8_out(socket.slot_name(), out_ptr, out_cap, out_len) }
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_socket_attachment2d_set_slot_name(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(s) => s.to_owned(),
            Err(status) => return status,
        };
        write_component::<SocketAttachment2D, String, &'static str>(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |_| Ok(name),
            engine::apply_socket_attachment_2d_slot_name,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_socket_attachment2d_get_offset_position(
    entity: FfiEntity,
    out: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |socket: &SocketAttachment2D| {
                out.write(FfiVec2::from(socket.offset_position()));
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_socket_attachment2d_set_offset_position(
    entity: FfiEntity,
    position: In<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let pos = match required(position) {
            Ok(&v) => Vec2::from(v),
            Err(err) => return report("position", err),
        };
        write_component::<SocketAttachment2D, Vec2, &'static str>(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |_| engine::check_finite_vec2(pos),
            engine::apply_socket_attachment_2d_offset_position,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_socket_attachment2d_get_offset_rotation(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |socket: &SocketAttachment2D| {
                out.write(socket.offset_rotation());
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_socket_attachment2d_set_offset_rotation(entity: FfiEntity, rotation: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<SocketAttachment2D, f32, &'static str>(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |_| engine::check_finite_f32(rotation),
            engine::apply_socket_attachment_2d_offset_rotation,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_socket_attachment2d_get_offset_scale(entity: FfiEntity, out: Out<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |socket: &SocketAttachment2D| {
                out.write(FfiVec2::from(socket.offset_scale()));
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_socket_attachment2d_set_offset_scale(entity: FfiEntity, scale: In<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let scale = match required(scale) {
            Ok(&v) => Vec2::from(v),
            Err(err) => return report("scale", err),
        };
        write_component::<SocketAttachment2D, Vec2, &'static str>(
            Entity::from(entity),
            SOCKET_OVERLAY,
            MISSING_SOCKET,
            |_| engine::check_finite_vec2(scale),
            engine::apply_socket_attachment_2d_offset_scale,
        )
    })
}

// ---------------------------------------------------------------------------
// TransformAnimationTarget2D
// ---------------------------------------------------------------------------

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform_animation_target2d_get_bone_index(
    entity: FfiEntity,
    out: Out<'_, u16>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            TARGET_OVERLAY,
            MISSING_TARGET,
            |target: &TransformAnimationTarget2D| {
                out.write(target.bone_index());
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform_animation_target2d_set_bone_index(entity: FfiEntity, bone_index: u16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<TransformAnimationTarget2D, u16, &'static str>(
            Entity::from(entity),
            TARGET_OVERLAY,
            MISSING_TARGET,
            |_| Ok(bone_index),
            engine::apply_transform_animation_target_2d_bone_index,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform_animation_target2d_get_import_scale(
    entity: FfiEntity,
    out: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            TARGET_OVERLAY,
            MISSING_TARGET,
            |target: &TransformAnimationTarget2D| {
                out.write(target.import_scale());
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform_animation_target2d_set_import_scale(
    entity: FfiEntity,
    import_scale: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<TransformAnimationTarget2D, f32, &'static str>(
            Entity::from(entity),
            TARGET_OVERLAY,
            MISSING_TARGET,
            |_| engine::check_finite_f32(import_scale),
            engine::apply_transform_animation_target_2d_import_scale,
        )
    })
}

// ---------------------------------------------------------------------------
// SkeletonCollider
// ---------------------------------------------------------------------------

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_collider_get_source(
    entity: FfiEntity,
    out_has: Out<'_, u8>,
    out_source: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() || out_source.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            COLLIDER_OVERLAY,
            MISSING_COLLIDER,
            |collider: &SkeletonCollider| {
                match collider.source() {
                    Some(src) => {
                        out_has.write(1);
                        out_source.write(FfiEntity::from(src));
                    }
                    None => {
                        out_has.write(0);
                        out_source.write(FfiEntity::from(Entity::PLACEHOLDER));
                    }
                }
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_collider_set_source(
    entity: FfiEntity,
    has_source: u8,
    source: FfiEntity,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let has_source = match parse_bool_byte(has_source, "has_source") {
            Ok(v) => v,
            Err(status) => return status,
        };
        let source = has_source.then(|| Entity::from(source));
        write_component::<SkeletonCollider, Option<Entity>, &'static str>(
            Entity::from(entity),
            COLLIDER_OVERLAY,
            MISSING_COLLIDER,
            |_| Ok(source),
            engine::apply_skeleton_collider_source,
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton_collider_get_slot_name(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_component_with(
            Entity::from(entity),
            COLLIDER_OVERLAY,
            MISSING_COLLIDER,
            |collider: &SkeletonCollider| {
                // SAFETY: Caller upholds `out_ptr` having `out_cap` writable bytes.
                unsafe { write_utf8_out(collider.slot_name(), out_ptr, out_cap, out_len) }
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton_collider_set_slot_name(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(s) => s.to_owned(),
            Err(status) => return status,
        };
        write_component::<SkeletonCollider, String, &'static str>(
            Entity::from(entity),
            COLLIDER_OVERLAY,
            MISSING_COLLIDER,
            |_| Ok(name),
            engine::apply_skeleton_collider_slot_name,
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton_collider_get_attachment_override(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_component_with(
            Entity::from(entity),
            COLLIDER_OVERLAY,
            MISSING_COLLIDER,
            |collider: &SkeletonCollider| {
                // SAFETY: Caller upholds `out_ptr` having `out_cap` writable bytes.
                unsafe { write_utf8_out(collider.attachment_override(), out_ptr, out_cap, out_len) }
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton_collider_set_attachment_override(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(s) => s.to_owned(),
            Err(status) => return status,
        };
        write_component::<SkeletonCollider, String, &'static str>(
            Entity::from(entity),
            COLLIDER_OVERLAY,
            MISSING_COLLIDER,
            |_| Ok(name),
            engine::apply_skeleton_collider_attachment_override,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_collider_get_is_trigger(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            COLLIDER_OVERLAY,
            MISSING_COLLIDER,
            |collider: &SkeletonCollider| {
                out.write(u8::from(collider.is_trigger()));
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_collider_set_is_trigger(entity: FfiEntity, is_trigger: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let is_trigger = match parse_bool_byte(is_trigger, "is_trigger") {
            Ok(v) => v,
            Err(status) => return status,
        };
        write_component::<SkeletonCollider, bool, &'static str>(
            Entity::from(entity),
            COLLIDER_OVERLAY,
            MISSING_COLLIDER,
            |_| Ok(is_trigger),
            engine::apply_skeleton_collider_is_trigger,
        )
    })
}

// ---------------------------------------------------------------------------
// RagdollMapping2D
// ---------------------------------------------------------------------------

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ragdoll_mapping2d_get_mode(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |mapping: &RagdollMapping2D| {
                out.write(mapping.mode() as u8);
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ragdoll_mapping2d_set_mode(entity: FfiEntity, mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(mode) = engine::ragdoll_mode_2d_from_raw(mode) else {
            return invalid_argument("unknown RagdollMode2D");
        };
        write_component::<RagdollMapping2D, RagdollMode2D, &'static str>(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |_| Ok(mode),
            engine::apply_ragdoll_mapping_2d_mode,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ragdoll_mapping2d_get_blend_duration(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |mapping: &RagdollMapping2D| {
                out.write(mapping.blend_duration());
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ragdoll_mapping2d_set_blend_duration(entity: FfiEntity, seconds: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<RagdollMapping2D, f32, &'static str>(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |_| engine::check_non_negative_finite_f32(seconds),
            engine::apply_ragdoll_mapping_2d_blend_duration,
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ragdoll_mapping2d_get_recovery_root_bone(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_component_with(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |mapping: &RagdollMapping2D| {
                // SAFETY: Caller upholds `out_ptr` having `out_cap` writable bytes.
                unsafe { write_utf8_out(mapping.recovery_root_bone(), out_ptr, out_cap, out_len) }
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ragdoll_mapping2d_set_recovery_root_bone(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(s) => s.to_owned(),
            Err(status) => return status,
        };
        write_component::<RagdollMapping2D, String, &'static str>(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |_| Ok(name),
            engine::apply_ragdoll_mapping_2d_recovery_root_bone,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ragdoll_mapping2d_get_phase(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |mapping: &RagdollMapping2D| {
                let raw = match mapping.phase() {
                    RagdollPhase::Animated => 0,
                    RagdollPhase::Entering => 1,
                    RagdollPhase::Simulated => 2,
                    RagdollPhase::Recovering => 3,
                };
                out.write(raw);
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ragdoll_mapping2d_get_blend_weight(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |mapping: &RagdollMapping2D| {
                out.write(mapping.blend_weight());
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ragdoll_mapping2d_bone_count(entity: FfiEntity, out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |mapping: &RagdollMapping2D| {
                out.write(mapping.bones().len() as u32);
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// # Safety
/// `name_ptr` must point to `name_cap` writable bytes when `name_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_ragdoll_mapping2d_get_bone(
    entity: FfiEntity,
    index: u32,
    name_ptr: *mut u8,
    name_cap: i32,
    name_len: Out<'_, u32>,
    out_has_body: Out<'_, u8>,
    out_body: Out<'_, FfiEntity>,
    out_weight: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has_body.is_null() || out_body.is_null() || out_weight.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |mapping: &RagdollMapping2D| {
                let Some(entry) = mapping.bones().get(index as usize) else {
                    return invalid_argument("ragdoll bone index out of range");
                };
                // SAFETY: Caller upholds `name_ptr` having `name_cap` writable bytes.
                let status = unsafe { write_utf8_out(&entry.bone_name, name_ptr, name_cap, name_len) };
                if status != StatusCode::Ok {
                    return status;
                }
                match entry.body_entity {
                    Some(body) => {
                        out_has_body.write(1);
                        out_body.write(FfiEntity::from(body));
                    }
                    None => {
                        out_has_body.write(0);
                        out_body.write(FfiEntity::from(Entity::PLACEHOLDER));
                    }
                }
                out_weight.write(entry.physics_weight);
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ragdoll_mapping2d_clear_bones(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<RagdollMapping2D, Vec<RagdollBoneEntry2D>, &'static str>(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |_| Ok(Vec::new()),
            engine::apply_ragdoll_mapping_2d_bones,
        )
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ragdoll_mapping2d_push_bone(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    has_body: u8,
    body: FfiEntity,
    physics_weight: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let bone_name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(s) => s.to_owned(),
            Err(status) => return status,
        };
        let has_body = match parse_bool_byte(has_body, "has_body") {
            Ok(v) => v,
            Err(status) => return status,
        };
        let body_entity = has_body.then(|| Entity::from(body));
        write_component::<RagdollMapping2D, RagdollBoneEntry2D, &'static str>(
            Entity::from(entity),
            RAGDOLL_OVERLAY,
            MISSING_RAGDOLL,
            |mapping| {
                if mapping.bones().len() >= MAX_RAGDOLL_BONES {
                    return Err("ragdoll bone table exceeds maximum capacity");
                }
                let weight = engine::check_ragdoll_bone_weight(physics_weight)?;
                Ok(RagdollBoneEntry2D::new(bone_name, body_entity).with_physics_weight(weight))
            },
            |mapping, entry| {
                let mut bones = mapping.bones().to_vec();
                bones.push(entry);
                engine::apply_ragdoll_mapping_2d_bones(mapping, bones);
            },
        )
    })
}
