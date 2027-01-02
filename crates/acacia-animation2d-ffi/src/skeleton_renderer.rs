//! C ABI exports for `SkeletonRenderer`.

use acacia_animation2d::{SkeletonRenderer, SkeletonRendererError, SlotTintOverride2D, engine};
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::checked_color;
use acacia_core::{Color, Entity, TextureRef};
use acacia_ffi_abi::{ArgError, In, Out, out_slice, required, slice};
use acacia_scripting_core::checked_write::{read_component_with, write_component};
use acacia_scripting_core::conversions::texture_ref;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::ffi_helpers::parse_bool_byte;

const OVERLAY: &str = "acacia.animation2d.skeleton_renderer";
const MISSING: &str = "entity has no SkeletonRenderer";

/// The color C# passes as `name`, or the status of a null pointer or a channel
/// outside `0..=1`, with the last error set.
fn read_color(color: In<'_, Color>, name: &'static str) -> Result<Color, StatusCode> {
    let color = required(color).map_err(|err| report(name, err))?;
    checked_color(color).ok_or_else(|| {
        set_last_error(&SkeletonRendererError::ColorOutOfRange.to_string());
        StatusCode::InvalidArgument
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_get_color(entity: FfiEntity, out: Out<'_, Color>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(Entity::from(entity), OVERLAY, MISSING, |renderer: &SkeletonRenderer| {
            out.write(renderer.color());
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_set_color(entity: FfiEntity, color: In<'_, Color>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let color = match read_color(color, "color") {
            Ok(color) => color,
            Err(status) => return status,
        };
        write_component::<SkeletonRenderer, Color, SkeletonRendererError>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| Ok(color),
            engine::apply_skeleton_renderer_color,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_get_dark_color(
    entity: FfiEntity,
    out_has: Out<'_, u8>,
    out_color: Out<'_, Color>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() {
            return report("out_has", ArgError::Null { len: None });
        }
        if out_color.is_null() {
            return report("out_color", ArgError::Null { len: None });
        }
        read_component_with(Entity::from(entity), OVERLAY, MISSING, |renderer: &SkeletonRenderer| {
            match renderer.dark_color() {
                Some(color) => {
                    out_has.write(1);
                    out_color.write(color);
                }
                None => {
                    out_has.write(0);
                    out_color.write(Color::BLACK);
                }
            }
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_set_dark_color(
    entity: FfiEntity,
    has_dark: u8,
    color: In<'_, Color>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let has_dark = match parse_bool_byte(has_dark, "has_dark") {
            Ok(v) => v,
            Err(status) => return status,
        };
        let dark = if has_dark {
            match read_color(color, "color") {
                Ok(color) => Some(color),
                Err(status) => return status,
            }
        } else {
            None
        };
        write_component::<SkeletonRenderer, Option<Color>, SkeletonRendererError>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| Ok(dark),
            engine::apply_skeleton_renderer_dark_color,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_get_fill(entity: FfiEntity, out: Out<'_, Color>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(Entity::from(entity), OVERLAY, MISSING, |renderer: &SkeletonRenderer| {
            out.write(renderer.fill());
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_set_fill(entity: FfiEntity, fill: In<'_, Color>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let fill = match read_color(fill, "fill") {
            Ok(fill) => fill,
            Err(status) => return status,
        };
        write_component::<SkeletonRenderer, Color, SkeletonRendererError>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| Ok(fill),
            engine::apply_skeleton_renderer_fill,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_get_sort_layer(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(Entity::from(entity), OVERLAY, MISSING, |renderer: &SkeletonRenderer| {
            out.write(renderer.sort_layer().index());
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_set_sort_layer(entity: FfiEntity, layer: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<SkeletonRenderer, SortLayer, &'static str>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| Ok(SortLayer::new(layer)),
            engine::apply_skeleton_renderer_sort_layer,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_get_sort_order(entity: FfiEntity, out: Out<'_, i16>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(Entity::from(entity), OVERLAY, MISSING, |renderer: &SkeletonRenderer| {
            out.write(renderer.sort_order().value());
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_set_sort_order(entity: FfiEntity, order: i16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<SkeletonRenderer, SortOrder, &'static str>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| Ok(SortOrder::new(order)),
            engine::apply_skeleton_renderer_sort_order,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_get_visible(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(Entity::from(entity), OVERLAY, MISSING, |renderer: &SkeletonRenderer| {
            out.write(u8::from(renderer.is_visible()));
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_set_visible(entity: FfiEntity, visible: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let visible = match parse_bool_byte(visible, "visible") {
            Ok(v) => v,
            Err(status) => return status,
        };
        write_component::<SkeletonRenderer, bool, &'static str>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| Ok(visible),
            engine::apply_skeleton_renderer_visible,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_get_premultiplied_alpha(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(Entity::from(entity), OVERLAY, MISSING, |renderer: &SkeletonRenderer| {
            out.write(u8::from(renderer.premultiplied_alpha()));
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_set_premultiplied_alpha(entity: FfiEntity, premultiplied: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let premultiplied = match parse_bool_byte(premultiplied, "premultiplied") {
            Ok(v) => v,
            Err(status) => return status,
        };
        write_component::<SkeletonRenderer, bool, &'static str>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| Ok(premultiplied),
            engine::apply_skeleton_renderer_premultiplied_alpha,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_get_texture_override(
    entity: FfiEntity,
    out: Out<'_, FfiTextureRef>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(Entity::from(entity), OVERLAY, MISSING, |renderer: &SkeletonRenderer| {
            out.write(FfiTextureRef::from(renderer.texture_override()));
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_set_texture_override(
    entity: FfiEntity,
    texture: In<'_, FfiTextureRef>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let texture = match texture_ref("texture", texture) {
            Ok(texture) => texture,
            Err(status) => return status,
        };
        write_component::<SkeletonRenderer, TextureRef, &'static str>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| Ok(texture),
            engine::apply_skeleton_renderer_texture_override,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_get_slot_tint_override(
    entity: FfiEntity,
    slot: u16,
    out_has: Out<'_, u8>,
    out_color: Out<'_, Color>,
    out_has_dark: Out<'_, u8>,
    out_dark: Out<'_, Color>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() || out_color.is_null() || out_has_dark.is_null() || out_dark.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(Entity::from(entity), OVERLAY, MISSING, |renderer: &SkeletonRenderer| {
            match renderer.slot_tint_override(slot) {
                Some(tint) => {
                    out_has.write(1);
                    out_color.write(tint.color);
                    match tint.dark_color {
                        Some(dark) => {
                            out_has_dark.write(1);
                            out_dark.write(dark);
                        }
                        None => {
                            out_has_dark.write(0);
                            out_dark.write(Color::BLACK);
                        }
                    }
                }
                None => {
                    out_has.write(0);
                    out_color.write(Color::WHITE);
                    out_has_dark.write(0);
                    out_dark.write(Color::BLACK);
                }
            }
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_set_slot_tint_override(
    entity: FfiEntity,
    slot: u16,
    color: In<'_, Color>,
    has_dark: u8,
    dark_color: In<'_, Color>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let color = match read_color(color, "color") {
            Ok(color) => color,
            Err(status) => return status,
        };
        let has_dark = match parse_bool_byte(has_dark, "has_dark") {
            Ok(v) => v,
            Err(status) => return status,
        };
        let dark_color = if has_dark {
            match read_color(dark_color, "dark_color") {
                Ok(color) => Some(color),
                Err(status) => return status,
            }
        } else {
            None
        };
        let mut override_tint = SlotTintOverride2D::default().with_color(color);
        override_tint.dark_color = dark_color;
        write_component::<SkeletonRenderer, (u16, SlotTintOverride2D), SkeletonRendererError>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| engine::check_skeleton_renderer_slot_tint(slot, override_tint),
            engine::apply_skeleton_renderer_slot_tint,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_clear_slot_tint_override(
    entity: FfiEntity,
    slot: u16,
    out_removed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_removed.is_null() {
            return report("out_removed", ArgError::Null { len: None });
        }
        let mut existed = false;
        let status = write_component::<SkeletonRenderer, u16, &'static str>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |renderer| {
                existed = renderer.slot_tint_override(slot).is_some();
                Ok(slot)
            },
            |renderer, slot| {
                let _ = renderer.clear_slot_tint_override(slot);
            },
        );
        if status == StatusCode::Ok {
            out_removed.write(u8::from(existed));
        }
        status
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton_renderer_clear_slot_tint_overrides(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<SkeletonRenderer, (), &'static str>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| Ok(()),
            |renderer, ()| renderer.clear_slot_tint_overrides(),
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable `u16` elements when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton_renderer_get_separator_slots(
    entity: FfiEntity,
    out_ptr: *mut u16,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        read_component_with(Entity::from(entity), OVERLAY, MISSING, |renderer: &SkeletonRenderer| {
            let slots = renderer.separator_slots();
            out_len.write(slots.len() as u32);
            if slots.is_empty() {
                return StatusCode::Ok;
            }
            if out_ptr.is_null() {
                return report("out_ptr", ArgError::Null { len: Some(slots.len()) });
            }
            // SAFETY: Caller guarantees `out_ptr` has `out_cap` writable `u16` slots.
            let out = match unsafe { out_slice(out_ptr, out_cap) } {
                Ok(slice) => slice,
                Err(err) => return report("out_ptr", err),
            };
            if out.len() < slots.len() {
                set_last_error("output buffer smaller than separator slot list");
                return StatusCode::InvalidArgument;
            }
            for (dst, &src) in out.iter_mut().zip(slots) {
                dst.write(src);
            }
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// # Safety
/// `slots_ptr` must point to `slots_len` readable `u16` elements when `slots_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton_renderer_set_separator_slots(
    entity: FfiEntity,
    slots_ptr: *const u16,
    slots_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let slots = if slots_len == 0 {
            Vec::new()
        } else {
            // SAFETY: Caller guarantees `slots_ptr` points to `slots_len` readable `u16` elements.
            match unsafe { slice(slots_ptr, slots_len) } {
                Ok(s) => s.to_vec(),
                Err(err) => return report("slots_ptr", err),
            }
        };
        write_component::<SkeletonRenderer, Vec<u16>, SkeletonRendererError>(
            Entity::from(entity),
            OVERLAY,
            MISSING,
            |_| engine::check_skeleton_renderer_separator_slots(slots),
            engine::apply_skeleton_renderer_separator_slots,
        )
    })
}
