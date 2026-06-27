//! FFI for `Camera2D`.
//!
//! The component get/set bridge lives in `acacia-scripting-core` because core
//! can operate through layout-compatible reads/writes against the registered
//! "Camera2D" component. Screen/world projection needs `acacia-render2d`
//! resources, so the domain FFI crate installs projection adapters at plugin
//! build time. This keeps the public C ABI stable without adding an
//! `acacia-render2d` dependency cycle to core.

use std::sync::OnceLock;

use acacia_core::{ComponentTypeId, Entity};

use crate::error_buffer::set_last_error;
use crate::ffi::world_ptr::with_world;
use crate::script_commands::PendingCamera2D;
use crate::status::StatusCode;
use crate::types::{FfiCamera2D, FfiEntity, FfiVec2};

/// Layout-equivalent mirror of `acacia_render2d::Camera2D`. Validated by the
/// workspace-wide layout assertions emitted by bindgen.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Camera2DLayout {
    zoom: f32,
    background_color: [f32; 4],
    viewport: [f32; 4],
    target_texture: u64,
    culling_mask: u32,
    priority: i32,
    enabled: u8,
    clear_mode: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Camera2DProjectionError {
    pub status: StatusCode,
    pub message: &'static str,
}

impl Camera2DProjectionError {
    pub fn new(status: StatusCode, message: &'static str) -> Self {
        Self { status, message }
    }
}

pub type Camera2DProjectionFn =
    fn(&acacia_ecs::World, Entity, FfiVec2) -> Result<FfiVec2, Camera2DProjectionError>;

static CAMERA2D_SCREEN_TO_WORLD: OnceLock<Camera2DProjectionFn> = OnceLock::new();
static CAMERA2D_WORLD_TO_SCREEN: OnceLock<Camera2DProjectionFn> = OnceLock::new();

pub fn install_camera2d_projection_adapters(
    screen_to_world: Camera2DProjectionFn,
    world_to_screen: Camera2DProjectionFn,
) {
    let _ = CAMERA2D_SCREEN_TO_WORLD.set(screen_to_world);
    let _ = CAMERA2D_WORLD_TO_SCREEN.set(world_to_screen);
}

fn ffi_from_layout(l: Camera2DLayout) -> FfiCamera2D {
    FfiCamera2D {
        zoom: l.zoom,
        background_color_r: l.background_color[0],
        background_color_g: l.background_color[1],
        background_color_b: l.background_color[2],
        background_color_a: l.background_color[3],
        viewport_x: l.viewport[0],
        viewport_y: l.viewport[1],
        viewport_width: l.viewport[2],
        viewport_height: l.viewport[3],
        target_texture: l.target_texture,
        culling_mask: l.culling_mask,
        priority: l.priority,
        enabled: l.enabled,
        clear_mode: l.clear_mode,
    }
}

fn invalid_camera_2d(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

fn require_unit(value: f32, name: &str) -> Result<(), StatusCode> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(())
    } else {
        set_last_error(&format!("{name} must be finite and in [0, 1]"));
        Err(StatusCode::InvalidArgument)
    }
}

fn validate_camera_2d(data: &FfiCamera2D) -> Result<(), StatusCode> {
    if !data.zoom.is_finite() || data.zoom <= 0.0 {
        return Err(invalid_camera_2d(
            "Camera2D zoom must be finite and greater than zero",
        ));
    }
    require_unit(data.background_color_r, "Camera2D background red")?;
    require_unit(data.background_color_g, "Camera2D background green")?;
    require_unit(data.background_color_b, "Camera2D background blue")?;
    require_unit(data.background_color_a, "Camera2D background alpha")?;
    if !data.viewport_x.is_finite()
        || !data.viewport_y.is_finite()
        || !data.viewport_width.is_finite()
        || !data.viewport_height.is_finite()
    {
        return Err(invalid_camera_2d("Camera2D viewport must be finite"));
    }
    if !(0.0..=1.0).contains(&data.viewport_x) || !(0.0..=1.0).contains(&data.viewport_y) {
        return Err(invalid_camera_2d(
            "Camera2D viewport origin must be in [0, 1]",
        ));
    }
    if data.viewport_width <= 0.0 || data.viewport_height <= 0.0 {
        return Err(invalid_camera_2d(
            "Camera2D viewport width and height must be greater than zero",
        ));
    }
    if data.viewport_x + data.viewport_width > 1.0 || data.viewport_y + data.viewport_height > 1.0 {
        return Err(invalid_camera_2d(
            "Camera2D viewport must fit within the normalized render target",
        ));
    }
    if data.enabled > 1 {
        return Err(invalid_camera_2d("Camera2D enabled must be 0 or 1"));
    }
    if data.clear_mode > 3 {
        return Err(invalid_camera_2d(
            "Camera2D clear_mode must be 0, 1, 2, or 3",
        ));
    }
    Ok(())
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
        viewport: [
            f.viewport_x,
            f.viewport_y,
            f.viewport_width,
            f.viewport_height,
        ],
        target_texture: f.target_texture,
        culling_mask: f.culling_mask,
        priority: f.priority,
        enabled: f.enabled,
        clear_mode: f.clear_mode,
    }
}

/// Lower an `FfiCamera2D` into the core read-through overlay representation.
///
/// `Camera2DLayout`/`acacia_render2d::Camera2D` cannot be named in the command/
/// overlay layer of `acacia-scripting-core`, so the overlay carries the fields
/// as primitives. Mirrors the 3D camera's `pending_camera_from_ffi`.
fn pending_from_ffi(f: FfiCamera2D) -> PendingCamera2D {
    PendingCamera2D {
        zoom: f.zoom,
        background_color_r: f.background_color_r,
        background_color_g: f.background_color_g,
        background_color_b: f.background_color_b,
        background_color_a: f.background_color_a,
        viewport_x: f.viewport_x,
        viewport_y: f.viewport_y,
        viewport_width: f.viewport_width,
        viewport_height: f.viewport_height,
        target_texture: f.target_texture,
        culling_mask: f.culling_mask,
        priority: f.priority,
        enabled: f.enabled,
        clear_mode: f.clear_mode,
    }
}

/// Reconstruct an `FfiCamera2D` from the core read-through overlay representation.
fn ffi_from_pending(p: PendingCamera2D) -> FfiCamera2D {
    FfiCamera2D {
        zoom: p.zoom,
        background_color_r: p.background_color_r,
        background_color_g: p.background_color_g,
        background_color_b: p.background_color_b,
        background_color_a: p.background_color_a,
        viewport_x: p.viewport_x,
        viewport_y: p.viewport_y,
        viewport_width: p.viewport_width,
        viewport_height: p.viewport_height,
        target_texture: p.target_texture,
        culling_mask: p.culling_mask,
        priority: p.priority,
        enabled: p.enabled,
        clear_mode: p.clear_mode,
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

/// Overwrite the entity's registered `Camera2D` component in place.
///
/// Shared by the immediate (editor) setter path and the deferred
/// `CoreCommand::SetCamera2D` flush arm so both write the live component
/// identically. The entity is assumed alive (the caller checks first). No-op if
/// `Camera2D` is not registered or the entity lacks it, mirroring the setter's
/// component-presence requirement (`set` does not insert).
pub(crate) fn write_camera_2d(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    camera: PendingCamera2D,
) {
    let layout = layout_from_ffi(ffi_from_pending(camera));
    let Some(tid) = camera2d_type_id(world) else {
        return;
    };
    // Find and overwrite the existing component in place. `Camera2DLayout`
    // matches the registered `Camera2D` component (verified by
    // `bindings/output/layout_assertions.rs`).
    let entries = world.iter_component_by_id(tid);
    for (ent, ptr) in entries {
        if ent == entity {
            unsafe {
                *(ptr as *const Camera2DLayout as *mut Camera2DLayout) = layout;
            }
            return;
        }
    }
}

/// Read the entity's Camera2D component.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCamera2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera2d_get(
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
        // Read-through overlay: during deferred dispatch, return this script's
        // own pending whole-camera write so it observes its own writes within
        // the same callback. The setter records a whole-component write, so the
        // overlay (when present) fully replaces the live read. Mirrors the 3D
        // `acacia_camera3d_get`.
        let ffi_cam = if crate::script_commands::is_deferred() {
            crate::script_commands::overlay_get_camera_2d(e)
                .map(ffi_from_pending)
                .unwrap_or_else(|| ffi_from_layout(layout))
        } else {
            ffi_from_layout(layout)
        };
        unsafe { *out = ffi_cam };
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
pub unsafe extern "C" fn acacia_camera2d_set(
    entity: FfiEntity,
    data: *const FfiCamera2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi_cam = unsafe { *data };
    if let Err(status) = validate_camera_2d(&ffi_cam) {
        return status;
    }
    let layout = layout_from_ffi(ffi_cam);

    // Deferred dispatch: validate against the live world, record the whole-
    // component write into this script's overlay (read-your-writes), and enqueue
    // a CoreCommand applied at the phase boundary. The live component is left
    // untouched until flush so other scripts see the start-of-phase snapshot.
    // Mirrors the 3D `acacia_camera3d_set` deferral.
    if crate::script_commands::is_deferred() {
        return match with_world(|world| {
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
            let pending = pending_from_ffi(ffi_cam);
            crate::script_commands::overlay_record_camera_2d(e, pending);
            crate::ffi::access::enqueue(crate::script_commands::CoreCommand::SetCamera2D {
                entity: e,
                camera: pending,
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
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

fn project_camera2d_point(
    entity: FfiEntity,
    input: *const FfiVec2,
    out: *mut FfiVec2,
    adapter: Option<Camera2DProjectionFn>,
    missing_adapter_message: &'static str,
) -> StatusCode {
    if input.is_null() || out.is_null() {
        set_last_error("null pointer passed to Camera2D projection");
        return StatusCode::InvalidArgument;
    }
    let Some(project) = adapter else {
        set_last_error(missing_adapter_message);
        return StatusCode::InternalError;
    };
    let point = unsafe { *input };

    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match project(world, e, point) {
            Ok(result) => {
                unsafe {
                    *out = result;
                }
                StatusCode::Ok
            }
            Err(err) => {
                set_last_error(err.message);
                err.status
            }
        }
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
/// # Safety
///
/// `screen_point` and `out` must be valid non-null pointers.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera2d_screen_to_world(
    entity: FfiEntity,
    screen_point: *const FfiVec2,
    out: *mut FfiVec2,
) -> StatusCode {
    project_camera2d_point(
        entity,
        screen_point,
        out,
        CAMERA2D_SCREEN_TO_WORLD.get().copied(),
        "Camera2D.ScreenToWorld adapter is not installed (add SpritePlugin)",
    )
}

/// Convert a world-space point into screen-space pixels.
///
/// # Safety
///
/// `world_point` and `out` must be valid non-null pointers.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera2d_world_to_screen(
    entity: FfiEntity,
    world_point: *const FfiVec2,
    out: *mut FfiVec2,
) -> StatusCode {
    project_camera2d_point(
        entity,
        world_point,
        out,
        CAMERA2D_WORLD_TO_SCREEN.get().copied(),
        "Camera2D.WorldToScreen adapter is not installed (add SpritePlugin)",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
        flush_core_commands, overlay_get_camera_2d, take_commands,
    };
    use acacia_ecs::world::World;

    /// Layout-compatible stand-in for `acacia_render2d::Camera2D`. The FFI looks
    /// the component up by the registered name "Camera2D" and reinterprets it as
    /// `Camera2DLayout`, so the test crate (which cannot depend on
    /// `acacia-render2d`) registers this identical-layout type under that name.
    /// The layout is pinned by `Camera2DLayout` and the workspace layout
    /// assertions; a mismatch here would scramble fields exactly as in prod.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct TestCamera2D {
        zoom: f32,
        background_color: [f32; 4],
        viewport: [f32; 4],
        target_texture: u64,
        culling_mask: u32,
        priority: i32,
        enabled: u8,
        clear_mode: u8,
    }

    /// Reset all thread-local dispatch state and build a world with a single
    /// entity owning a "Camera2D" component with distinct, non-default fields.
    fn setup() -> (World, FfiEntity) {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<TestCamera2D>("Camera2D");
        let entity = world.spawn();
        world.add_component(
            entity,
            TestCamera2D {
                zoom: 1.0,
                background_color: [0.1, 0.2, 0.3, 1.0],
                viewport: [0.0, 0.0, 1.0, 1.0],
                target_texture: 0,
                culling_mask: u32::MAX,
                priority: 2,
                enabled: 1,
                clear_mode: 1,
            },
        );
        (world, FfiEntity::from(entity))
    }

    fn camera(zoom: f32, priority: i32) -> FfiCamera2D {
        FfiCamera2D {
            zoom,
            background_color_r: 0.4,
            background_color_g: 0.5,
            background_color_b: 0.6,
            background_color_a: 1.0,
            viewport_x: 0.0,
            viewport_y: 0.0,
            viewport_width: 1.0,
            viewport_height: 1.0,
            target_texture: 0,
            culling_mask: u32::MAX,
            priority,
            enabled: 1,
            clear_mode: 1,
        }
    }

    fn get_cam(entity: FfiEntity) -> FfiCamera2D {
        let mut out = FfiCamera2D {
            zoom: f32::NAN,
            background_color_r: f32::NAN,
            background_color_g: f32::NAN,
            background_color_b: f32::NAN,
            background_color_a: f32::NAN,
            viewport_x: f32::NAN,
            viewport_y: f32::NAN,
            viewport_width: f32::NAN,
            viewport_height: f32::NAN,
            target_texture: 0,
            culling_mask: 0,
            priority: -1,
            enabled: 0,
            clear_mode: 0,
        };
        let status = unsafe { acacia_camera2d_get(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn set_cam(entity: FfiEntity, cam: FfiCamera2D) -> StatusCode {
        unsafe { acacia_camera2d_set(entity, &cam) }
    }

    fn live_camera(world: &World, entity: FfiEntity) -> TestCamera2D {
        *world
            .get_component::<TestCamera2D>(acacia_core::Entity::from(entity))
            .unwrap()
    }

    #[test]
    fn camera_2d_set_rejects_invalid_ffi_values() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);

        let mut cam = camera(1.0, 0);
        cam.zoom = 0.0;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.background_color_a = f32::NAN;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.viewport_width = 0.0;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.enabled = 2;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.clear_mode = 4;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    /// Read-your-writes: in deferred mode, `acacia_camera2d_set` then
    /// `acacia_camera2d_get` returns the freshly written value within the same
    /// overlay scope, while the live world stays untouched.
    #[test]
    fn deferred_read_your_writes_camera_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        assert_eq!(set_cam(entity, camera(3.5, 7)), StatusCode::Ok);
        let read = get_cam(entity);
        assert_eq!(read.zoom, 3.5, "must read its own write");
        assert_eq!(read.priority, 7, "must read its own write");
        assert_eq!(read.background_color_r, 0.4);
        assert_eq!(read.viewport_width, 1.0);
        assert_eq!(read.clear_mode, 1);

        // Live component is untouched (write was only deferred + overlaid).
        let live = live_camera(&world, entity);
        assert_eq!(live.zoom, 1.0, "live world must not be mutated");
        assert_eq!(live.priority, 2, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cross-script snapshot: script A's pending camera write must NOT leak into
    /// script B's overlay scope; B sees the start-of-phase snapshot.
    #[test]
    fn deferred_cross_script_camera_2d_sees_snapshot() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        begin_script_overlay();
        assert_eq!(set_cam(entity, camera(9.0, 5)), StatusCode::Ok);
        assert_eq!(get_cam(entity).zoom, 9.0, "A sees its own write");
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(
            get_cam(entity).zoom,
            1.0,
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        assert_eq!(get_cam(entity).priority, 2, "B sees the live snapshot");
        end_script_overlay();

        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cross-phase visibility: a deferred camera write is NOT live during the
    /// dispatch scope, but after `flush_core_commands` the live component
    /// reflects it. The per-script overlay is also cleared once the scope ends,
    /// so no pending write survives the flush.
    #[test]
    fn deferred_camera_2d_write_becomes_live_after_flush() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        assert_eq!(set_cam(entity, camera(4.25, 8)), StatusCode::Ok);
        end_script_overlay();

        // Overlay cleared at scope end; live component still at the old value.
        assert!(
            overlay_get_camera_2d(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        assert_eq!(
            live_camera(&world, entity).zoom,
            1.0,
            "live world must not be mutated before flush"
        );

        // The world pointer must be released before flush takes &mut world.
        clear_world_ptr();
        exit_deferred();
        flush_core_commands(&mut world);

        let after = live_camera(&world, entity);
        assert_eq!(
            after.zoom, 4.25,
            "next phase must observe the flushed write"
        );
        assert_eq!(
            after.priority, 8,
            "next phase must observe the flushed write"
        );
        assert_eq!(
            after.background_color,
            [0.4, 0.5, 0.6, 1.0],
            "whole-component write replaces every field after flush"
        );
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay or buffered command.
    #[test]
    fn non_deferred_camera_2d_writes_are_immediate() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        // Deferred is OFF (editor path).

        assert_eq!(set_cam(entity, camera(2.5, 4)), StatusCode::Ok);
        assert_eq!(get_cam(entity).zoom, 2.5);

        let live = live_camera(&world, entity);
        assert_eq!(live.zoom, 2.5, "live world reflects write immediately");
        assert_eq!(live.priority, 4, "live world reflects write immediately");
        assert!(
            take_commands().is_empty(),
            "immediate path must not defer a command"
        );

        clear_world_ptr();
    }
}
