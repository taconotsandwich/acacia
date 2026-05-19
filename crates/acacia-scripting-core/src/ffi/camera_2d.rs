//! FFI for `Camera2D`.
//!
//! **Foundation status**: these FFI entry points exist so the C# bindgen
//! produces a complete `NativeMethods.g.cs` (avoiding `EntryPointNotFoundException`
//! at runtime when a script calls them). They currently route the calls
//! through layout-compatible reads/writes against the registered "Camera2D"
//! component, looked up by name. The `2d/sprite` branch will replace the
//! body of these functions with direct `acacia_sprite::Camera2D` usage and
//! resource-driven screen-to-world conversion.
//!
//! Restriction (foundation only): the screen<->world conversion functions
//! return `Unsupported` until the sprite branch wires `ScreenSize` and
//! `PixelsPerUnit` resources in (they need an `acacia-sprite` dep we cannot
//! take here without creating a cycle via `acacia-animation -> acacia-node ->
//! acacia-scripting-core`).

use acacia_core::ComponentTypeId;

use crate::error_buffer::set_last_error;
use crate::ffi::world_ptr::with_world;
use crate::status::StatusCode;
use crate::types::{FfiCamera2D, FfiEntity, FfiVec2};

/// Layout-equivalent mirror of `acacia_sprite::Camera2D`. Validated by the
/// workspace-wide layout assertions emitted by bindgen.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Camera2DLayout {
    zoom: f32,
    background_color: [f32; 4],
    priority: i32,
}

fn ffi_from_layout(l: Camera2DLayout) -> FfiCamera2D {
    FfiCamera2D {
        zoom: l.zoom,
        background_color_r: l.background_color[0],
        background_color_g: l.background_color[1],
        background_color_b: l.background_color[2],
        background_color_a: l.background_color[3],
        priority: l.priority,
    }
}

fn layout_from_ffi(f: FfiCamera2D) -> Camera2DLayout {
    Camera2DLayout {
        zoom: f.zoom,
        background_color: [
            f.background_color_r,
            f.background_color_g,
            f.background_color_b,
            f.background_color_a,
        ],
        priority: f.priority,
    }
}

/// Look up the `Camera2D` component type by name. Foundation requires that
/// `SpritePlugin` has registered it before any FFI call.
fn camera2d_type_id(world: &acacia_ecs::World) -> Option<ComponentTypeId> {
    world
        .component_registry()
        .iter()
        .find(|info| info.name == "Camera2D")
        .map(|info| info.type_id)
}

/// Read the entity's Camera2D component.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCamera2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera_2d_get(
    entity: FfiEntity,
    out: *mut FfiCamera2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(tid) = camera2d_type_id(world) else {
            set_last_error("Camera2D component not registered (add SpritePlugin)");
            return StatusCode::ComponentNotFound;
        };
        if !world.has_component_by_id(e, tid) {
            set_last_error("entity has no Camera2D");
            return StatusCode::ComponentNotFound;
        }
        // Safety: Camera2DLayout's layout matches the registered Camera2D
        // component (verified by `bindings/output/layout_assertions.rs`).
        let ptr = match world.iter_component_by_id(tid) {
            v => v.into_iter().find(|(ent, _)| *ent == e).map(|(_, p)| p),
        };
        let Some(ptr) = ptr else {
            set_last_error("entity has no Camera2D");
            return StatusCode::ComponentNotFound;
        };
        let layout = unsafe { *(ptr as *const Camera2DLayout) };
        unsafe { *out = ffi_from_layout(layout) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the entity's Camera2D component.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiCamera2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera_2d_set(
    entity: FfiEntity,
    data: *const FfiCamera2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let layout = layout_from_ffi(unsafe { *data });
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(tid) = camera2d_type_id(world) else {
            set_last_error("Camera2D component not registered (add SpritePlugin)");
            return StatusCode::ComponentNotFound;
        };
        if !world.has_component_by_id(e, tid) {
            set_last_error("entity has no Camera2D (set requires existing component)");
            return StatusCode::ComponentNotFound;
        }
        // Find and overwrite the existing component in place.
        let entries = world.iter_component_by_id(tid);
        for (ent, ptr) in entries {
            if ent == e {
                unsafe {
                    *(ptr as *const Camera2DLayout as *mut Camera2DLayout) = layout;
                }
                return StatusCode::Ok;
            }
        }
        set_last_error("entity has no Camera2D");
        StatusCode::ComponentNotFound
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Convert a screen-space pixel point into world-space.
///
/// Foundation-only: returns `Unsupported`. The `2d/sprite` branch implements
/// the math, depending on `ScreenSize` and `PixelsPerUnit` resources from
/// `acacia-sprite` which this crate cannot import without a dependency cycle.
///
/// # Safety
///
/// `screen_point` and `out` must be valid non-null pointers.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera_2d_screen_to_world(
    _entity: FfiEntity,
    _screen_point: *const FfiVec2,
    _out: *mut FfiVec2,
) -> StatusCode {
    set_last_error(
        "Camera2D.ScreenToWorld is unimplemented in 2d/foundation; ships in 2d/sprite",
    );
    StatusCode::InternalError
}

/// Convert a world-space point into screen-space pixels.
///
/// Foundation-only: returns `Unsupported`. See `acacia_camera_2d_screen_to_world`.
///
/// # Safety
///
/// `world_point` and `out` must be valid non-null pointers.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera_2d_world_to_screen(
    _entity: FfiEntity,
    _world_point: *const FfiVec2,
    _out: *mut FfiVec2,
) -> StatusCode {
    set_last_error(
        "Camera2D.WorldToScreen is unimplemented in 2d/foundation; ships in 2d/sprite",
    );
    StatusCode::InternalError
}
