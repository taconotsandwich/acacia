use acacia_core::engine::EntityBits;
use std::cell::Cell;

use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, Out, out_slice, slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_ui_api::{UICodecError, UICommandError, value_codec::MAX_CODEC_BYTES};

/// FFI-safe UICanvas data. The `document_id` is a 16-byte UUID (RFC 4122
/// big-endian). `render_mode` encodes: 0 = ScreenSpaceOverlay, 1 =
/// ScreenSpaceCamera, 2 = WorldSpace. `scale_mode` encodes: 0 =
/// ConstantPixelSize, 1 = ScaleWithScreenSize, 2 = ConstantPhysicalSize.
/// `screen_match_mode` encodes: 0 = MatchWidthOrHeight, 1 = Expand, 2 =
/// Shrink. `frame_mode` encodes: 0 = Window, 1 = CameraFrame. `target_window`
/// is an acacia window id. `target_camera` is an entity handle for
/// ScreenSpaceCamera mode (required) or ScreenSpaceOverlay with
/// `frame_mode == CameraFrame` (optional). `world_placement` is an entity
/// handle for WorldSpace mode and is required when `render_mode` is
/// WorldSpace.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiUICanvas {
    pub document_id: [u8; 16],
    pub render_mode: u8,
    pub scale_mode: u8,
    pub target_window: u64,
    pub sort_layer: u8,
    pub sort_order: i16,
    pub target_camera: u64,
    pub world_placement: u64,
    pub reference_resolution_x: f32,
    pub reference_resolution_y: f32,
    pub screen_match_mode: u8,
    pub match_width_or_height: f32,
    pub pixels_per_unit: f32,
    pub world_size_x: f32,
    pub world_size_y: f32,
    pub depth_test: u8,
    pub face_camera: u8,
    pub integer_scale: u8,
    pub frame_mode: u8,
}

/// FFI-safe UICanvasMount data: the canvas `host` (an entity handle, 0 for a
/// canvas drawn on its own window) and the element entity of it whose content
/// box the mounted canvas fills.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiUICanvasMount {
    pub host: u64,
    pub element: u64,
}

/// FFI-safe DOM bounding rectangle in logical window coordinates.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiDomRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub(crate) fn render_mode_to_u8(mode: acacia_ui_mount::RenderMode) -> u8 {
    match mode {
        acacia_ui_mount::RenderMode::ScreenSpaceOverlay => 0,
        acacia_ui_mount::RenderMode::ScreenSpaceCamera => 1,
        acacia_ui_mount::RenderMode::WorldSpace => 2,
    }
}

pub(crate) fn u8_to_render_mode(v: u8) -> Option<acacia_ui_mount::RenderMode> {
    match v {
        0 => Some(acacia_ui_mount::RenderMode::ScreenSpaceOverlay),
        1 => Some(acacia_ui_mount::RenderMode::ScreenSpaceCamera),
        2 => Some(acacia_ui_mount::RenderMode::WorldSpace),
        _ => None,
    }
}

pub(crate) fn frame_mode_to_u8(mode: acacia_ui_mount::CanvasFrameMode) -> u8 {
    match mode {
        acacia_ui_mount::CanvasFrameMode::Window => 0,
        acacia_ui_mount::CanvasFrameMode::CameraFrame => 1,
    }
}

pub(crate) fn u8_to_frame_mode(v: u8) -> Option<acacia_ui_mount::CanvasFrameMode> {
    match v {
        0 => Some(acacia_ui_mount::CanvasFrameMode::Window),
        1 => Some(acacia_ui_mount::CanvasFrameMode::CameraFrame),
        _ => None,
    }
}

pub(crate) fn scale_mode_to_u8(mode: acacia_ui_mount::CanvasScaleMode) -> u8 {
    match mode {
        acacia_ui_mount::CanvasScaleMode::ConstantPixelSize => 0,
        acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize => 1,
        acacia_ui_mount::CanvasScaleMode::ConstantPhysicalSize => 2,
    }
}

pub(crate) fn u8_to_scale_mode(v: u8) -> Option<acacia_ui_mount::CanvasScaleMode> {
    match v {
        0 => Some(acacia_ui_mount::CanvasScaleMode::ConstantPixelSize),
        1 => Some(acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize),
        2 => Some(acacia_ui_mount::CanvasScaleMode::ConstantPhysicalSize),
        _ => None,
    }
}

pub(crate) fn screen_match_mode_to_u8(mode: acacia_ui_mount::CanvasScreenMatchMode) -> u8 {
    match mode {
        acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight => 0,
        acacia_ui_mount::CanvasScreenMatchMode::Expand => 1,
        acacia_ui_mount::CanvasScreenMatchMode::Shrink => 2,
    }
}

pub(crate) fn u8_to_screen_match_mode(v: u8) -> Option<acacia_ui_mount::CanvasScreenMatchMode> {
    match v {
        0 => Some(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight),
        1 => Some(acacia_ui_mount::CanvasScreenMatchMode::Expand),
        2 => Some(acacia_ui_mount::CanvasScreenMatchMode::Shrink),
        _ => None,
    }
}

pub(crate) fn optional_entity_to_bits(entity: Option<acacia_core::Entity>) -> u64 {
    entity.map(FfiEntity::from).map(|entity| entity.0).unwrap_or(0)
}

pub(crate) fn bits_to_optional_entity(bits: u64) -> Option<acacia_core::Entity> {
    if bits == 0 {
        None
    } else {
        Some(acacia_core::Entity::from(FfiEntity(bits)))
    }
}

pub(crate) fn ui_document_handle(
    world: &acacia_ecs::World,
    document_id: [u8; 16],
) -> acacia_loader::Handle<acacia_node::NodeAsset> {
    let asset_id = acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(document_id));
    if asset_id == acacia_core::AssetId::NIL {
        return acacia_loader::Handle::new(asset_id);
    }

    world
        .get_resource::<acacia_loader::AssetServer>()
        .map(|server| server.load::<acacia_node::NodeAsset>(asset_id))
        .unwrap_or_else(|| acacia_loader::Handle::new(asset_id))
}

pub(crate) fn validate_target_camera(
    world: &acacia_ecs::World,
    target_camera_bits: u64,
) -> Result<Option<acacia_render::CameraRef>, StatusCode> {
    let Some(target_camera) = bits_to_optional_entity(target_camera_bits) else {
        return Ok(None);
    };

    if !world.is_alive(target_camera) {
        set_last_error("target camera entity is not alive");
        return Err(StatusCode::InvalidArgument);
    }
    if !acacia_render::is_camera_target(world, target_camera) {
        set_last_error("target camera entity is not registered as a render camera target");
        return Err(StatusCode::InvalidArgument);
    }

    Ok(Some(acacia_render::engine::camera_ref_from_entity_unchecked(
        target_camera,
    )))
}

pub(crate) fn validate_world_placement(
    world: &acacia_ecs::World,
    world_placement_bits: u64,
) -> Result<Option<acacia_ui_mount::UIWorldPlacement>, StatusCode> {
    let Some(world_placement) = bits_to_optional_entity(world_placement_bits) else {
        return Ok(None);
    };

    if !world.is_alive(world_placement) {
        set_last_error("world placement entity is not alive");
        return Err(StatusCode::InvalidArgument);
    }
    #[cfg(feature = "dimension-2d")]
    if world
        .get_component::<acacia_ecs::transform2d::Transform2D>(world_placement)
        .is_some()
    {
        return Ok(Some(acacia_ui_mount::engine::world_placement_from_entity_unchecked(
            world_placement,
        )));
    }
    #[cfg(feature = "dimension-3d")]
    if world
        .get_component::<acacia_ecs::Transform3D>(world_placement)
        .is_some()
    {
        return Ok(Some(acacia_ui_mount::engine::world_placement_from_entity_unchecked(
            world_placement,
        )));
    }

    set_last_error("world placement entity has no transform in an enabled dimension");
    Err(StatusCode::InvalidArgument)
}

pub(crate) fn validate_screen_space_camera_target(
    mode: acacia_ui_mount::RenderMode,
    target_camera: Option<acacia_render::CameraRef>,
) -> Result<(), StatusCode> {
    if mode == acacia_ui_mount::RenderMode::ScreenSpaceCamera && target_camera.is_none() {
        set_last_error("screen-space camera UICanvas requires target_camera");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn validate_world_space_placement(
    mode: acacia_ui_mount::RenderMode,
    world_placement: Option<acacia_ui_mount::UIWorldPlacement>,
) -> Result<(), StatusCode> {
    if mode == acacia_ui_mount::RenderMode::WorldSpace && world_placement.is_none() {
        set_last_error("world-space UICanvas requires world_placement");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn validate_target_window(
    world: &acacia_ecs::World,
    target_window: u64,
) -> Result<acacia_core::WindowId, StatusCode> {
    let id = acacia_core::engine::window_id_from_raw(target_window);
    if let Some(windows) = world.get_resource::<acacia_window::Windows>() {
        if !windows.contains(id) {
            set_last_error("target window does not exist");
            return Err(StatusCode::InvalidArgument);
        }
        return Ok(id);
    }
    if id != acacia_window::PRIMARY_WINDOW_ID {
        set_last_error("target window does not exist");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(id)
}

/// Whether `entity` is a live canvas, reporting why when it is not.
pub(crate) fn require_canvas(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if world.get_component::<acacia_ui_mount::UICanvas>(entity).is_none() {
        set_last_error("entity has no UICanvas");
        return Err(StatusCode::ComponentNotFound);
    }
    Ok(())
}

pub(crate) fn validate_canvas_world_settings(ffi: &FfiUICanvas) -> Result<(), StatusCode> {
    if !ffi.reference_resolution_x.is_finite()
        || !ffi.reference_resolution_y.is_finite()
        || ffi.reference_resolution_x <= 0.0
        || ffi.reference_resolution_y <= 0.0
    {
        set_last_error("reference_resolution must be finite and greater than zero");
        return Err(StatusCode::InvalidArgument);
    }
    if !ffi.match_width_or_height.is_finite() || !(0.0..=1.0).contains(&ffi.match_width_or_height) {
        set_last_error("match_width_or_height must be finite and between 0 and 1");
        return Err(StatusCode::InvalidArgument);
    }
    if !ffi.pixels_per_unit.is_finite() || ffi.pixels_per_unit <= 0.0 {
        set_last_error("pixels_per_unit must be finite and greater than zero");
        return Err(StatusCode::InvalidArgument);
    }
    if !ffi.world_size_x.is_finite()
        || !ffi.world_size_y.is_finite()
        || ffi.world_size_x <= 0.0
        || ffi.world_size_y <= 0.0
    {
        set_last_error("world_size must be finite and greater than zero");
        return Err(StatusCode::InvalidArgument);
    }
    if ffi.integer_scale > 1 {
        set_last_error("integer_scale must be 0 or 1");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn optional_ffi_entity(entity: Option<Entity>) -> FfiEntity {
    FfiEntity(optional_entity_to_bits(entity))
}

pub(crate) fn resolve_canvas_arg(canvas: FfiEntity) -> Entity {
    bits_to_optional_entity(canvas.0).unwrap_or(Entity::PLACEHOLDER)
}

pub(crate) fn require_out<T>(name: &'static str, out: &Out<'_, T>) -> Result<(), StatusCode> {
    if out.is_null() {
        return Err(report(name, ArgError::Null { len: None }));
    }
    Ok(())
}

/// # Safety
/// Caller must guarantee `ptr` points to `len` readable bytes when `len > 0`.
pub(crate) unsafe fn read_utf8_arg<'a>(name: &'static str, ptr: *const u8, len: i32) -> Result<&'a str, StatusCode> {
    // SAFETY: forwarded from caller's FFI contract.
    match unsafe { utf8(ptr, len) } {
        Ok(text) => {
            if text.len() > MAX_CODEC_BYTES {
                set_last_error("UI string argument exceeded maximum size");
                return Err(StatusCode::InvalidArgument);
            }
            Ok(text)
        }
        Err(err) => Err(report(name, err)),
    }
}

/// # Safety
/// Caller must guarantee `ptr` points to `len` readable bytes when `len > 0`.
pub(crate) unsafe fn read_bytes_arg<'a>(name: &'static str, ptr: *const u8, len: i32) -> Result<&'a [u8], StatusCode> {
    // SAFETY: forwarded from caller's FFI contract.
    match unsafe { slice(ptr, len) } {
        Ok(bytes) => {
            if bytes.len() > MAX_CODEC_BYTES {
                set_last_error("UI byte buffer argument exceeded maximum size");
                return Err(StatusCode::InvalidArgument);
            }
            Ok(bytes)
        }
        Err(err) => Err(report(name, err)),
    }
}

/// Write `bytes` into a caller-owned buffer following the Acacia probe
/// contract: always writes `bytes.len()` to `out_len`; when `out_cap < bytes.len()`
/// writes zero bytes to `out_ptr` and returns `StatusCode::Ok` so the caller can
/// resize and retry.
///
/// # Safety
/// Caller must guarantee `out_ptr` points to `out_cap` writable bytes when
/// `out_cap > 0`.
pub(crate) unsafe fn write_bytes_out(
    bytes: &[u8],
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    if out_len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    // SAFETY: caller guarantees `out_ptr` has `out_cap` writable bytes when `out_cap > 0`.
    let out = match unsafe { out_slice(out_ptr, out_cap) } {
        Ok(out) => out,
        Err(err) => return report("out_ptr", err),
    };
    let Ok(needed) = u32::try_from(bytes.len()) else {
        set_last_error("UI output buffer exceeded u32 length");
        return StatusCode::InternalError;
    };
    out_len.write(needed);
    if bytes.is_empty() || out.len() < bytes.len() {
        return StatusCode::Ok;
    }
    for (dst, &src) in out.iter_mut().zip(bytes) {
        dst.write(src);
    }
    StatusCode::Ok
}

/// Write `entities` into a caller-owned `FfiEntity` buffer following the same
/// probe contract as [`write_bytes_out`].
///
/// # Safety
/// Caller must guarantee `out_elements` points to `out_cap` writable
/// `FfiEntity` slots when `out_cap > 0`.
pub(crate) unsafe fn write_entities_out(
    entities: &[Entity],
    out_elements: *mut FfiEntity,
    out_cap: i32,
    out_count: Out<'_, u32>,
) -> StatusCode {
    if out_count.is_null() {
        return report("out_count", ArgError::Null { len: None });
    }
    // SAFETY: caller guarantees `out_elements` has `out_cap` writable slots when `out_cap > 0`.
    let out = match unsafe { out_slice(out_elements, out_cap) } {
        Ok(out) => out,
        Err(err) => return report("out_elements", err),
    };
    let Ok(needed) = u32::try_from(entities.len()) else {
        set_last_error("UI entity list exceeded u32 length");
        return StatusCode::InternalError;
    };
    out_count.write(needed);
    if entities.is_empty() || out.len() < entities.len() {
        return StatusCode::Ok;
    }
    for (dst, &entity) in out.iter_mut().zip(entities) {
        dst.write(FfiEntity::from(entity));
    }
    StatusCode::Ok
}

/// What [`acacia_ui_last_error`] answers when no `UICommandError` is kept.
const NO_ERROR: u32 = u32::MAX;

thread_local! {
    /// The `UICommandError` the last refused UI call on this thread failed
    /// with, by its number, until it is read.
    static REFUSED: Cell<u32> = const { Cell::new(NO_ERROR) };
}

/// Take the number of the `UICommandError` a UI call on this thread failed
/// with, and forget it. The largest `u32` when there is none, as after a call
/// that failed for another reason.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_last_error() -> u32 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || REFUSED.replace(NO_ERROR))
}

/// The status `err` crosses the C ABI as, keeping it for
/// [`acacia_ui_last_error`] and its message as the last error.
pub fn ui_error_status(err: UICommandError) -> StatusCode {
    REFUSED.set(err as u32);
    set_last_error(&err.to_string());
    match err {
        UICommandError::UnknownElement | UICommandError::StaleGeneration => StatusCode::EntityDead,
        UICommandError::WrongValueKind
        | UICommandError::PropertyNotWritable
        | UICommandError::TopologyMutation
        | UICommandError::UnknownProperty
        | UICommandError::PropertyNotReadable
        | UICommandError::UnknownBinding
        | UICommandError::UnknownCollection
        | UICommandError::UnknownField
        | UICommandError::DuplicateKey
        | UICommandError::MissingKey
        | UICommandError::ParentCycle
        | UICommandError::EmptyEventType => StatusCode::InvalidArgument,
    }
}

pub(crate) fn codec_error_status(err: UICodecError) -> StatusCode {
    REFUSED.set(NO_ERROR);
    set_last_error(&err.to_string());
    StatusCode::InvalidArgument
}

pub(crate) fn no_world_status() -> StatusCode {
    REFUSED.set(NO_ERROR);
    if crate::fallback::with_dom_fallback(|_| ()).is_some() {
        set_last_error("UI operation requires the live world");
        StatusCode::Unsupported
    } else {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    }
}

pub(crate) fn resolve_canvas_in_world(
    world: &acacia_ecs::World,
    canvas: FfiEntity,
    element: Entity,
) -> Result<Entity, StatusCode> {
    acacia_ui_mount::dom::ops::resolve_canvas(world, resolve_canvas_arg(canvas), element).map_err(ui_error_status)
}

pub(crate) fn with_instance_read<T>(
    canvas: FfiEntity,
    element: Option<Entity>,
    f: impl FnOnce(&acacia_ecs::World, &acacia_ui_mount::MountedUIInstance) -> Result<T, UICommandError>,
) -> Option<Result<T, StatusCode>> {
    acacia_scripting_core::ffi::access::read_world(|world| {
        let canvas_entity = match element {
            Some(el) => resolve_canvas_in_world(world, canvas, el)?,
            None => resolve_canvas_arg(canvas),
        };
        let Some(store) = world.get_resource::<acacia_ui_mount::UIDocumentStore>() else {
            return Err(ui_error_status(UICommandError::UnknownElement));
        };
        let Some(state) = store.get(canvas_entity) else {
            return Err(ui_error_status(UICommandError::UnknownElement));
        };
        f(world, state).map_err(ui_error_status)
    })
}

pub(crate) fn with_instance_write<T>(
    canvas: FfiEntity,
    element: Option<Entity>,
    f: impl FnOnce(&mut acacia_ecs::World, &mut acacia_ui_mount::MountedUIInstance) -> Result<T, UICommandError>,
) -> Option<Result<T, StatusCode>> {
    acacia_scripting_core::ffi::access::write_world(|world| {
        let canvas_entity = match element {
            Some(el) => resolve_canvas_in_world(world, canvas, el)?,
            None => resolve_canvas_arg(canvas),
        };
        acacia_ui_mount::UIDocumentStore::with_instance_mut(world, canvas_entity, f)
            .unwrap_or(Err(UICommandError::UnknownElement))
            .map_err(ui_error_status)
    })
}

pub(crate) fn finish_bool_write(
    world_result: Option<Result<bool, StatusCode>>,
    fallback: impl FnOnce(&dyn crate::fallback::UIDomFallback) -> Result<bool, StatusCode>,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    let result = match world_result {
        Some(res) => res,
        None => match crate::fallback::with_dom_fallback(fallback) {
            Some(res) => res,
            None => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        },
    };
    match result {
        Ok(changed) => {
            out_changed.write(u8::from(changed));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}
