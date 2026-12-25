use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Color, Entity};
use acacia_ffi_abi::{ArgError, In, Out, copy_exact, query_out_slice, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_get_value, overlay_record_value, push_world_command,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

const OVERLAY: &str = "acacia.render.TextRenderer";

fn read_state(entity: Entity) -> Result<Option<acacia_render::TextRenderer>, StatusCode> {
    with_world(|world| {
        if !world.is_alive(entity) {
            return Err(StatusCode::EntityDead);
        }
        if is_deferred()
            && let Some(pending) = overlay_get_value::<Option<acacia_render::TextRenderer>>(entity, OVERLAY)
        {
            return Ok(pending);
        }
        Ok(world
            .get_component::<acacia_render::TextRenderer>(entity)
            .map(|component| component.clone()))
    })
    .unwrap_or(Err(StatusCode::InternalError))
}

pub(crate) fn text_renderer_exists(world: &acacia_ecs::World, entity: Entity) -> bool {
    if is_deferred()
        && let Some(pending) = overlay_get_value::<Option<acacia_render::TextRenderer>>(entity, OVERLAY)
    {
        return pending.is_some();
    }
    world.get_component::<acacia_render::TextRenderer>(entity).is_some()
}

fn read_renderer(entity: Entity) -> Result<acacia_render::TextRenderer, StatusCode> {
    read_state(entity)?.ok_or_else(|| {
        set_last_error("entity has no TextRenderer");
        StatusCode::ComponentNotFound
    })
}

fn write_renderer(entity: Entity, renderer: Option<acacia_render::TextRenderer>) -> StatusCode {
    if is_deferred() {
        overlay_record_value(entity, OVERLAY, renderer.clone());
    }
    let apply = move |world: &mut acacia_ecs::World| {
        if !world.is_alive(entity) {
            return;
        }
        if let Some(renderer) = renderer {
            world.add_component(entity, renderer);
        } else {
            world.remove_component::<acacia_render::TextRenderer>(entity);
        }
    };
    if is_deferred() {
        push_world_command(apply);
        StatusCode::Ok
    } else {
        with_world_mut(apply)
            .map(|()| StatusCode::Ok)
            .unwrap_or(StatusCode::InternalError)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiTextRenderer {
    pub font_id: [u8; 16],
    pub font_size: f32,
    pub color: Color,
    pub sort_layer: u8,
    pub sort_order: i16,
    pub visible: u8,
    pub pixels_per_unit: f32,
    pub max_width: f32,
    pub raster_mode: u8,
}

impl FfiTextRenderer {
    fn checked_fields(self) -> Result<acacia_render::engine::ValidatedTextRendererFields, StatusCode> {
        if self.visible > 1 {
            set_last_error("Visible must be zero or one");
            return Err(StatusCode::InvalidArgument);
        }
        let Some(raster_mode) = acacia_render::engine::text_renderer_raster_mode_from_raw(self.raster_mode) else {
            set_last_error("RasterMode must be Smooth (0), Sdf (1), or Pixel (2)");
            return Err(StatusCode::InvalidArgument);
        };
        acacia_render::engine::check_text_renderer_fields(
            AssetId::from_uuid(uuid::Uuid::from_bytes(self.font_id)),
            self.font_size,
            self.color,
            SortLayer::new(self.sort_layer),
            SortOrder::new(self.sort_order),
            self.visible != 0,
            self.pixels_per_unit,
            self.max_width,
            raster_mode,
        )
        .map_err(|error| {
            set_last_error(&error.to_string());
            StatusCode::InvalidArgument
        })
    }

    fn renderer(self, text: String) -> Result<acacia_render::TextRenderer, StatusCode> {
        let fields = self.checked_fields()?;
        Ok(acacia_render::engine::build_text_renderer(fields, text))
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_text_renderer_get(entity: FfiEntity, out_data: Out<'_, FfiTextRenderer>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_data.is_null() {
            return report("out_data", ArgError::Null { len: None });
        }
        let renderer = match read_renderer(Entity::from(entity)) {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        out_data.write(FfiTextRenderer {
            font_id: *renderer.font().value().as_bytes(),
            font_size: renderer.font_size(),
            color: renderer.color(),
            sort_layer: renderer.sort_layer().index(),
            sort_order: renderer.sort_order().value(),
            visible: u8::from(renderer.visible()),
            pixels_per_unit: renderer.pixels_per_unit(),
            max_width: renderer.max_width(),
            raster_mode: renderer.raster_mode() as u8,
        });
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_text_renderer_set(entity: FfiEntity, data: In<'_, FfiTextRenderer>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        let fields = match data.checked_fields() {
            Ok(fields) => fields,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        let mut renderer = match read_renderer(entity) {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        acacia_render::engine::apply_text_renderer_fields(&mut renderer, fields);
        write_renderer(entity, Some(renderer))
    })
}

/// The longest text a renderer takes, in bytes.
const MAX_TEXT_BYTES: i32 = 1_048_576;

fn text_too_long() -> StatusCode {
    set_last_error("text requires valid UTF-8 of at most 1 MiB");
    StatusCode::InvalidArgument
}

/// # Safety
/// `text` points to `text_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_text_renderer_add(
    entity: FfiEntity,
    data: In<'_, FfiTextRenderer>,
    text: *const u8,
    text_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        if text_len > MAX_TEXT_BYTES {
            return text_too_long();
        }
        // SAFETY: C# passes `text` as `text_len` readable UTF-8 bytes.
        let text = match unsafe { utf8(text, text_len) } {
            Ok(text) => text.to_owned(),
            Err(err) => return report("text", err),
        };
        let renderer = match data.renderer(text) {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        match read_state(entity) {
            Ok(Some(_)) => StatusCode::AlreadyExists,
            Ok(None) => write_renderer(entity, Some(renderer)),
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_text_renderer_remove(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let entity = Entity::from(entity);
        match read_renderer(entity) {
            Ok(_) => write_renderer(entity, None),
            Err(status) => status,
        }
    })
}

/// # Safety
/// `out_text` is null or points to `out_capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_text_renderer_text_read(
    entity: FfiEntity,
    out_text: *mut u8,
    out_capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_text` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_text, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_text", err);
                return -1;
            }
        };
        let Ok(renderer) = read_renderer(Entity::from(entity)) else {
            return -1;
        };
        let copied = copy_exact(out, renderer.text().as_bytes());
        i32::try_from(copied.required).unwrap_or(-1)
    })
}

/// # Safety
/// `text` points to `text_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_text_renderer_text_set(
    entity: FfiEntity,
    text: *const u8,
    text_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if text_len > MAX_TEXT_BYTES {
            return text_too_long();
        }
        // SAFETY: C# passes `text` as `text_len` readable UTF-8 bytes.
        let text = match unsafe { utf8(text, text_len) } {
            Ok(text) => text.to_owned(),
            Err(err) => return report("text", err),
        };
        let entity = Entity::from(entity);
        let mut renderer = match read_renderer(entity) {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        renderer.set_text(text);
        write_renderer(entity, Some(renderer))
    })
}

#[cfg(test)]
#[path = "tests/text_renderer.rs"]
mod tests;
