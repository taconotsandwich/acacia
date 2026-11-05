use super::*;
use acacia_core::{AssetId, Entity};
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_get_value, overlay_record_value, push_world_command,
};
use acacia_scripting_core::types::FfiColor;

const OVERLAY: &str = "acacia.ui.TextRenderer";

fn read_state(entity: Entity) -> Result<Option<acacia_ui::TextRenderer>, StatusCode> {
    with_world(|world| {
        if !world.is_alive(entity) {
            return Err(StatusCode::EntityDead);
        }
        if is_deferred() {
            if let Some(pending) =
                overlay_get_value::<Option<acacia_ui::TextRenderer>>(entity, OVERLAY)
            {
                return Ok(pending);
            }
        }
        Ok(world
            .get_component::<acacia_ui::TextRenderer>(entity)
            .map(|renderer| renderer.clone()))
    })
    .unwrap_or(Err(StatusCode::InternalError))
}

pub(crate) fn text_renderer_exists(world: &acacia_ecs::World, entity: Entity) -> bool {
    if is_deferred() {
        if let Some(pending) = overlay_get_value::<Option<acacia_ui::TextRenderer>>(entity, OVERLAY)
        {
            return pending.is_some();
        }
    }
    world
        .get_component::<acacia_ui::TextRenderer>(entity)
        .is_some()
}

fn read_renderer(entity: Entity) -> Result<acacia_ui::TextRenderer, StatusCode> {
    read_state(entity)?.ok_or_else(|| {
        set_last_error("entity has no TextRenderer");
        StatusCode::ComponentNotFound
    })
}

fn write_renderer(entity: Entity, renderer: Option<acacia_ui::TextRenderer>) -> StatusCode {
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
            world.remove_component::<acacia_ui::TextRenderer>(entity);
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
    pub color: FfiColor,
    pub sorting_order: i32,
    pub visible: u8,
    pub pixels_per_unit: f32,
    pub max_width: f32,
}

impl FfiTextRenderer {
    fn renderer(self, text: String) -> Result<acacia_ui::TextRenderer, StatusCode> {
        if self.visible > 1 {
            set_last_error("Visible must be zero or one");
            return Err(StatusCode::InvalidArgument);
        }
        let renderer = acacia_ui::TextRenderer {
            text,
            font: AssetId::from_uuid(uuid::Uuid::from_bytes(self.font_id)),
            font_size: self.font_size,
            color: [self.color.r, self.color.g, self.color.b, self.color.a],
            sorting_order: self.sorting_order,
            visible: self.visible != 0,
            pixels_per_unit: self.pixels_per_unit,
            max_width: self.max_width,
        };
        renderer.validate().map_err(|error| {
            set_last_error(error);
            StatusCode::InvalidArgument
        })?;
        Ok(renderer)
    }
}

/// # Safety
/// `out_data` must point to one writable FfiTextRenderer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_text_renderer_get(
    entity: FfiEntity,
    out_data: *mut FfiTextRenderer,
) -> StatusCode {
    if out_data.is_null() {
        return StatusCode::InvalidArgument;
    }
    let renderer = match read_renderer(Entity::from(entity)) {
        Ok(renderer) => renderer,
        Err(status) => return status,
    };
    unsafe {
        *out_data = FfiTextRenderer {
            font_id: *renderer.font.uuid().as_bytes(),
            font_size: renderer.font_size,
            color: FfiColor {
                r: renderer.color[0],
                g: renderer.color[1],
                b: renderer.color[2],
                a: renderer.color[3],
            },
            sorting_order: renderer.sorting_order,
            visible: u8::from(renderer.visible),
            pixels_per_unit: renderer.pixels_per_unit,
            max_width: renderer.max_width,
        };
    }
    StatusCode::Ok
}

/// # Safety
/// `data` must point to one readable FfiTextRenderer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_text_renderer_set(
    entity: FfiEntity,
    data: *const FfiTextRenderer,
) -> StatusCode {
    if data.is_null() {
        return StatusCode::InvalidArgument;
    }
    let Ok(replacement) = (unsafe { *data }).renderer(String::new()) else {
        return StatusCode::InvalidArgument;
    };
    let entity = Entity::from(entity);
    let original = match read_renderer(entity) {
        Ok(renderer) => renderer,
        Err(status) => return status,
    };
    write_renderer(
        entity,
        Some(acacia_ui::TextRenderer {
            text: original.text,
            ..replacement
        }),
    )
}

unsafe fn read_text(pointer: *const u8, len: i32) -> Result<String, StatusCode> {
    if !(0..=1_048_576).contains(&len) || (pointer.is_null() && len != 0) {
        set_last_error("text requires valid UTF-8 of at most 1 MiB");
        return Err(StatusCode::InvalidArgument);
    }
    if len == 0 {
        return Ok(String::new());
    }
    std::str::from_utf8(unsafe { std::slice::from_raw_parts(pointer, len as usize) })
        .map(str::to_owned)
        .map_err(|_| {
            set_last_error("text is not valid UTF-8");
            StatusCode::InvalidArgument
        })
}

/// # Safety
/// `data` and `text` must be readable for their stated sizes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_text_renderer_add(
    entity: FfiEntity,
    data: *const FfiTextRenderer,
    text: *const u8,
    text_len: i32,
) -> StatusCode {
    if data.is_null() {
        return StatusCode::InvalidArgument;
    }
    let text = match unsafe { read_text(text, text_len) } {
        Ok(text) => text,
        Err(status) => return status,
    };
    let renderer = match (unsafe { *data }).renderer(text) {
        Ok(renderer) => renderer,
        Err(status) => return status,
    };
    let entity = Entity::from(entity);
    match read_state(entity) {
        Ok(Some(_)) => StatusCode::AlreadyExists,
        Ok(None) => write_renderer(entity, Some(renderer)),
        Err(status) => status,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_text_renderer_remove(entity: FfiEntity) -> StatusCode {
    let entity = Entity::from(entity);
    match read_renderer(entity) {
        Ok(_) => write_renderer(entity, None),
        Err(status) => status,
    }
}

/// # Safety
/// When non-null, `out_text` must be writable for `out_capacity` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_text_renderer_text_read(
    entity: FfiEntity,
    out_text: *mut u8,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return -1;
    }
    let Ok(renderer) = read_renderer(Entity::from(entity)) else {
        return -1;
    };
    let bytes = renderer.text.as_bytes();
    if !out_text.is_null() && out_capacity as usize >= bytes.len() {
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_text, bytes.len());
        }
    }
    i32::try_from(bytes.len()).unwrap_or(-1)
}

/// # Safety
/// `text` must be readable for `text_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_text_renderer_text_set(
    entity: FfiEntity,
    text: *const u8,
    text_len: i32,
) -> StatusCode {
    let text = match unsafe { read_text(text, text_len) } {
        Ok(text) => text,
        Err(status) => return status,
    };
    let entity = Entity::from(entity);
    let mut renderer = match read_renderer(entity) {
        Ok(renderer) => renderer,
        Err(status) => return status,
    };
    renderer.text = text;
    write_renderer(entity, Some(renderer))
}
