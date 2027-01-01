//! Where a canvas sits: the window it is drawn on, the screen camera that
//! frames it, and the size its layout is run at.
//!
//! Nothing here reads the DOM. Layout asks these for the box it fills, and
//! paint and input ask them for the rectangle a canvas occupies on screen, so
//! all three agree on one answer.

use std::collections::HashMap;

use acacia_core::WindowId;
use acacia_ecs::World;
use acacia_gpu::RuntimeRenderTextureRegistry;
use acacia_render::CameraViewport;
use acacia_rhi::Handle;
use acacia_ui_paint::{UIScreenCameraAuthoringPreview, UIScreenCameraAuthoringTarget};
use acacia_ui_style::{ColorScheme, SafeArea};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState, WindowTheme, Windows};

use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode};
use crate::mounted::MountedUIInstance;
use crate::systems::UIFrameContext;

fn logical_size_from_window_state(ws: &WindowState) -> (f32, f32) {
    let scale = (ws.scale_factor as f32).max(0.0001);
    ((ws.width as f32 / scale).max(1.0), (ws.height as f32 / scale).max(1.0))
}

pub fn window_logical_sizes_into(world: &World, sizes: &mut HashMap<WindowId, (f32, f32)>) {
    sizes.clear();
    if let Some(windows) = world.get_resource::<Windows>() {
        for id in windows.ids() {
            if let Some(state) = windows.get(id) {
                sizes.insert(id, logical_size_from_window_state(state));
            }
        }
    }
    if let Some(ws) = world.get_resource::<WindowState>() {
        sizes.insert(PRIMARY_WINDOW_ID, logical_size_from_window_state(&ws));
    }
    if sizes.is_empty() {
        sizes.insert(PRIMARY_WINDOW_ID, (1920.0, 1080.0));
    }
}

/// What the platform draws over a window, in the layout pixels a document is
/// measured in. The backend reports the insets in physical pixels, like every
/// other measurement on a window, so they are divided by the same scale its
/// size is.
fn logical_safe_area_from_window_state(ws: &WindowState) -> SafeArea {
    let scale = (ws.scale_factor as f32).max(0.0001);
    let inset = |value: f32| (value / scale).max(0.0);
    SafeArea {
        top: inset(ws.safe_area.top),
        right: inset(ws.safe_area.right),
        bottom: inset(ws.safe_area.bottom),
        left: inset(ws.safe_area.left),
    }
}

/// The safe area of every window, for the canvases drawn on them. A canvas
/// framed by a camera rather than by the window is still read on that window's
/// surface, so it is answered with that window's insets.
pub fn window_safe_areas_into(world: &World, insets: &mut HashMap<WindowId, SafeArea>) {
    insets.clear();
    if let Some(windows) = world.get_resource::<Windows>() {
        for id in windows.ids() {
            if let Some(state) = windows.get(id) {
                insets.insert(id, logical_safe_area_from_window_state(state));
            }
        }
    }
    if let Some(ws) = world.get_resource::<WindowState>() {
        insets.insert(PRIMARY_WINDOW_ID, logical_safe_area_from_window_state(&ws));
    }
}

fn color_scheme_from_window_state(ws: &WindowState) -> Option<ColorScheme> {
    match ws.theme {
        WindowTheme::Light => Some(ColorScheme::Light),
        WindowTheme::Dark => Some(ColorScheme::Dark),
        WindowTheme::System => None,
    }
}

/// The preferred color scheme reported by every window that specifies one.
pub(crate) fn window_color_schemes_into(world: &World, schemes: &mut HashMap<WindowId, ColorScheme>) {
    schemes.clear();
    if let Some(windows) = world.get_resource::<Windows>() {
        for id in windows.ids() {
            if let Some(state) = windows.get(id)
                && let Some(scheme) = color_scheme_from_window_state(state)
            {
                schemes.insert(id, scheme);
            }
        }
    }
    if let Some(ws) = world.get_resource::<WindowState>()
        && let Some(scheme) = color_scheme_from_window_state(&ws)
    {
        schemes.insert(PRIMARY_WINDOW_ID, scheme);
    }
}

/// Compute the bottom virtual keyboard inset (in layout pixels) per window from
/// `WindowState.keyboard_inset_bottom`.
pub fn window_keyboard_insets_into(world: &World, insets: &mut HashMap<WindowId, f32>) {
    insets.clear();
    let logical_from_ws = |ws: &WindowState| -> f32 {
        let scale = (ws.scale_factor as f32).max(0.0001);
        (ws.keyboard_inset_bottom / scale).max(0.0)
    };
    if let Some(windows) = world.get_resource::<Windows>() {
        for id in windows.ids() {
            if let Some(state) = windows.get(id) {
                insets.insert(id, logical_from_ws(state));
            }
        }
    }
    if let Some(ws) = world.get_resource::<WindowState>() {
        insets.insert(PRIMARY_WINDOW_ID, logical_from_ws(&ws));
    }
}

pub fn window_scale_factors_into(world: &World, scales: &mut HashMap<WindowId, f32>) {
    scales.clear();
    if let Some(windows) = world.get_resource::<Windows>() {
        for id in windows.ids() {
            if let Some(state) = windows.get(id) {
                scales.insert(id, (state.scale_factor as f32).max(0.0001));
            }
        }
    }
    if let Some(ws) = world.get_resource::<WindowState>() {
        scales.insert(PRIMARY_WINDOW_ID, (ws.scale_factor as f32).max(0.0001));
    }
}

/// CSS lengths are in a pixel of 1/96 inch.
const CSS_PIXELS_PER_INCH: f32 = 96.0;

/// Logical pixels per CSS pixel on the monitor `ws` is on. A window whose
/// monitor reports no density keeps one logical pixel per CSS pixel.
fn physical_size_scale_from_window_state(ws: &WindowState) -> f32 {
    let scale = (ws.scale_factor as f32).max(0.0001);
    ws.pixels_per_inch
        .filter(|ppi| ppi.is_finite() && *ppi > 0.0)
        .map_or(1.0, |ppi| ppi / (CSS_PIXELS_PER_INCH * scale))
}

pub fn window_physical_size_scales_into(world: &World, scales: &mut HashMap<WindowId, f32>) {
    scales.clear();
    if let Some(windows) = world.get_resource::<Windows>() {
        for id in windows.ids() {
            if let Some(state) = windows.get(id) {
                scales.insert(id, physical_size_scale_from_window_state(state));
            }
        }
    }
    if let Some(ws) = world.get_resource::<WindowState>() {
        scales.insert(PRIMARY_WINDOW_ID, physical_size_scale_from_window_state(&ws));
    }
}

pub fn authoring_screen_camera_target(
    state: &MountedUIInstance,
    preview: Option<&UIScreenCameraAuthoringPreview>,
) -> Option<UIScreenCameraAuthoringTarget> {
    // A mounted canvas is framed by its element, never by a camera or a
    // preview of one.
    if state.mount.is_some() {
        return None;
    }
    match state.render_mode {
        crate::canvas::RenderMode::ScreenSpaceOverlay => {
            if state.frame_mode == crate::canvas::CanvasFrameMode::CameraFrame
                && let Some(camera) = state.target_camera
            {
                return preview.and_then(|preview| preview.camera_targets.get(&camera).copied());
            }
            preview.and_then(|preview| preview.main_target)
        }
        crate::canvas::RenderMode::ScreenSpaceCamera => {
            preview.and_then(|preview| preview.target_for(state.target_camera))
        }
        crate::canvas::RenderMode::WorldSpace => None,
    }
}

pub fn screen_camera_viewports_into(
    world: &World,
    viewports: &mut HashMap<acacia_core::Entity, CameraViewport>,
    target_sizes: &mut HashMap<acacia_core::Entity, [u32; 2]>,
) {
    acacia_render::collect_camera_viewports(world, viewports);
    for viewport in viewports.values_mut() {
        *viewport = viewport.sanitized();
    }
    let mut targets: HashMap<acacia_core::Entity, u64> = HashMap::new();
    acacia_render::collect_camera_target_textures(world, &mut targets);
    let registry = world.get_resource::<RuntimeRenderTextureRegistry>();
    target_sizes.clear();
    for (entity, bits) in targets {
        let size = registry
            .as_deref()
            .and_then(|registry| registry.get(Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER)))
            .map_or([0, 0], |texture| [texture.width, texture.height]);
        target_sizes.insert(entity, size);
    }
}

fn viewport_array(viewport: CameraViewport) -> [f32; 4] {
    [viewport.x, viewport.y, viewport.width, viewport.height]
}

/// The camera entity and rectangle a screen-camera canvas is drawn through,
/// while it has one.
fn screen_camera_for_state(
    state: &MountedUIInstance,
    viewports: &HashMap<acacia_core::Entity, CameraViewport>,
) -> Option<(acacia_core::Entity, CameraViewport)> {
    if state.render_mode != crate::canvas::RenderMode::ScreenSpaceCamera || state.mount.is_some() {
        return None;
    }
    let camera = state.target_camera?;
    Some((camera, *viewports.get(&camera)?))
}

/// Whether `state` frames itself inside a camera viewport rectangle rather than
/// the full window.
pub(crate) fn canvas_uses_camera_viewport(state: &MountedUIInstance) -> bool {
    state.render_mode == crate::canvas::RenderMode::ScreenSpaceCamera
        || (state.render_mode == crate::canvas::RenderMode::ScreenSpaceOverlay
            && state.frame_mode == crate::canvas::CanvasFrameMode::CameraFrame)
}

/// The part of its window a camera-framed canvas is drawn on, in normalized
/// window coordinates `[x, y, width, height]`.
///
/// - `ScreenSpaceCamera`: always reads `state.target_camera`; returns `None`
///   when the camera is missing, inactive, or draws into a render texture.
/// - `ScreenSpaceOverlay` with [`CanvasFrameMode::CameraFrame`]: only the
///   primary window draws cameras, so any other `state.target_window` returns
///   `None` and covers that full window. On the primary window, reads
///   `state.target_camera` when set (never falling back to another camera if it
///   is gone, inactive, or targets a render texture), or
///   `frame_context.main_window_camera` when unset. Returns `None` when no
///   valid window camera applies, leaving the canvas on the full window.
pub fn screen_camera_viewport_for_state(state: &MountedUIInstance, frame_context: &UIFrameContext) -> Option<[f32; 4]> {
    if state.mount.is_some() {
        return None;
    }
    match state.render_mode {
        crate::canvas::RenderMode::ScreenSpaceCamera => {
            let (camera, viewport) = screen_camera_for_state(state, &frame_context.camera_viewports)?;
            (!frame_context.camera_target_sizes.contains_key(&camera)).then_some(viewport_array(viewport))
        }
        crate::canvas::RenderMode::ScreenSpaceOverlay
            if state.frame_mode == crate::canvas::CanvasFrameMode::CameraFrame =>
        {
            if state.target_window != PRIMARY_WINDOW_ID {
                return None;
            }
            let camera = match state.target_camera {
                Some(explicit) => explicit,
                None => frame_context.main_window_camera?,
            };
            if frame_context.camera_target_sizes.contains_key(&camera) {
                return None;
            }
            let viewport = *frame_context.camera_viewports.get(&camera)?;
            Some(viewport_array(viewport))
        }
        crate::canvas::RenderMode::ScreenSpaceOverlay | crate::canvas::RenderMode::WorldSpace => None,
    }
}

/// Single resolved logical window rectangle `[x, y, width, height]` and layout
/// viewport size `(viewport_width, viewport_height)` for an unmounted
/// screen-space canvas.
///
/// Layout, integer scale, drawing (`canvas_screen_rect`), and pointer hit
/// testing all derive from this one rectangle.
pub(crate) fn resolved_window_canvas_rect(
    state: &MountedUIInstance,
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UIScreenCameraAuthoringPreview>,
    runtime_viewport: Option<[f32; 4]>,
) -> Option<([f32; 4], (f32, f32))> {
    if state.render_mode == crate::canvas::RenderMode::WorldSpace {
        return None;
    }
    if let Some(target) = authoring_screen_camera_target(state, preview) {
        let [x, y, width, height] = target.rect;
        if width <= 0 || height <= 0 {
            return None;
        }
        return Some((
            [x as f32, y as f32, width as f32, height as f32],
            target.logical_target_size(),
        ));
    }
    let (window_width, window_height) = sizes.get(&state.target_window).copied()?;
    if canvas_uses_camera_viewport(state) {
        if let Some([x, y, width, height]) = runtime_viewport {
            let rect = [
                x * window_width,
                y * window_height,
                width * window_width,
                height * window_height,
            ];
            return Some((rect, (rect[2].max(1.0), rect[3].max(1.0))));
        }
        if state.render_mode == crate::canvas::RenderMode::ScreenSpaceCamera {
            return None;
        }
    }
    Some(([0.0, 0.0, window_width, window_height], (window_width, window_height)))
}

/// The size in pixels of the render texture a screen-camera canvas is drawn
/// into, and the part of it the camera draws, when its camera draws into one.
fn screen_camera_texture_for_state(
    state: &MountedUIInstance,
    frame_context: &UIFrameContext,
) -> Option<([u32; 2], [f32; 4])> {
    let (camera, viewport) = screen_camera_for_state(state, &frame_context.camera_viewports)?;
    let size = *frame_context.camera_target_sizes.get(&camera)?;
    Some((size, viewport_array(viewport)))
}

pub fn canvas_viewport_size(state: &MountedUIInstance, frame_context: &UIFrameContext) -> Option<(f32, f32)> {
    if let Some(mount) = &state.mount {
        return mount.placement.map(|placement| (placement.size[0], placement.size[1]));
    }
    if let Some(target) = authoring_screen_camera_target(state, frame_context.authoring_preview.as_ref()) {
        return Some(target.logical_target_size());
    }
    // A render texture has no scale factor: its pixels are layout pixels.
    if let Some(([width, height], [_, _, vp_width, vp_height])) = screen_camera_texture_for_state(state, frame_context)
    {
        let size = (width as f32 * vp_width, height as f32 * vp_height);
        return (size.0 >= 1.0 && size.1 >= 1.0).then_some(size);
    }
    let runtime_viewport = screen_camera_viewport_for_state(state, frame_context);
    if let Some((_, viewport_size)) = resolved_window_canvas_rect(
        state,
        &frame_context.window_sizes,
        frame_context.authoring_preview.as_ref(),
        runtime_viewport,
    ) {
        return Some(viewport_size);
    }
    frame_context.window_sizes.get(&state.target_window).copied()
}

/// Physical target pixels per logical viewport unit on `state`'s presentation
/// surface: the authoring target's scale factor while previewed, `1.0` when
/// drawn into a camera render texture (whose texels are already physical), and
/// the target window's display scale factor otherwise.
pub(crate) fn canvas_target_pixel_scale(state: &MountedUIInstance, frame_context: &UIFrameContext) -> f32 {
    if state.mount.is_some() {
        return 1.0;
    }
    if let Some(target) = authoring_screen_camera_target(state, frame_context.authoring_preview.as_ref()) {
        return target.target_scale_factor;
    }
    if screen_camera_texture_for_state(state, frame_context).is_some() {
        return 1.0;
    }
    frame_context.window_scale(state.target_window)
}

/// Where a canvas is drawn on its window, in logical window pixels, together
/// with the viewport size its layout is measured against.
///
/// The pointer path maps a window position onto a canvas through the same two
/// facts. This is the way back out: something holding a rectangle in canvas
/// space and needing to say where it is on the window reads its placement here.
///
/// A world-space canvas is not a rectangle on any window and reports nothing,
/// the same answer the pointer path gives it.
///
/// A mounted canvas sits where its element's content box is on its host's
/// window, and reports nothing while that box is not on one.
pub fn canvas_window_placement(
    state: &MountedUIInstance,
    frame_context: &UIFrameContext,
) -> Option<([f32; 4], (f32, f32))> {
    if let Some(mount) = &state.mount {
        let placement = mount.placement?;
        let [width, height] = placement.size;
        let rect = placement.to_window?.map_rect([0.0, 0.0, width, height]);
        return Some((rect, (width, height)));
    }
    let runtime_viewport = screen_camera_viewport_for_state(state, frame_context);
    resolved_window_canvas_rect(
        state,
        &frame_context.window_sizes,
        frame_context.authoring_preview.as_ref(),
        runtime_viewport,
    )
}

pub fn canvas_layout_size(state: &MountedUIInstance, viewport_width: f32, viewport_height: f32) -> (f32, f32) {
    // A mounted canvas is laid out in its element at the size of the box,
    // whatever it would scale itself to on a window of its own.
    if state.mount.is_some() {
        return (viewport_width, viewport_height);
    }
    match state.render_mode {
        crate::canvas::RenderMode::WorldSpace => (
            (state.world_size[0] * state.pixels_per_unit).max(1.0),
            (state.world_size[1] * state.pixels_per_unit).max(1.0),
        ),
        crate::canvas::RenderMode::ScreenSpaceOverlay | crate::canvas::RenderMode::ScreenSpaceCamera => {
            match state.scale_mode {
                CanvasScaleMode::ConstantPixelSize => (viewport_width, viewport_height),
                CanvasScaleMode::ScaleWithScreenSize => {
                    scale_with_screen_size_canvas_size(state, viewport_width, viewport_height)
                }
                CanvasScaleMode::ConstantPhysicalSize => {
                    let scale = state.physical_size_scale.max(0.0001);
                    ((viewport_width / scale).max(1.0), (viewport_height / scale).max(1.0))
                }
            }
        }
    }
}

/// The box the document is laid out in: the canvas' own size inside the
/// viewport it is drawn into.
///
/// Layout measures the document against it and the viewport units are
/// hundredths of it, so both read the same answer from here.
pub(crate) fn canvas_size(state: &MountedUIInstance, frame_context: &UIFrameContext) -> Option<(f32, f32)> {
    let (viewport_width, viewport_height) = canvas_viewport_size(state, frame_context)?;
    Some(canvas_layout_size(state, viewport_width, viewport_height))
}

fn scale_with_screen_size_canvas_size(
    state: &MountedUIInstance,
    viewport_width: f32,
    viewport_height: f32,
) -> (f32, f32) {
    if state.integer_scale {
        return crate::integer_scale::resolve_integer_canvas_scale(
            viewport_width,
            viewport_height,
            state.target_pixel_scale,
            state.reference_resolution,
            state.screen_match_mode,
            state.match_width_or_height,
        )
        .layout_size;
    }
    let reference_width = state.reference_resolution[0].max(1.0);
    let reference_height = state.reference_resolution[1].max(1.0);
    let width_scale = (viewport_width / reference_width).max(0.0001);
    let height_scale = (viewport_height / reference_height).max(0.0001);
    let scale = match state.screen_match_mode {
        CanvasScreenMatchMode::MatchWidthOrHeight => {
            let match_height = state.match_width_or_height.clamp(0.0, 1.0);
            let log_width = width_scale.ln();
            let log_height = height_scale.ln();
            ((1.0 - match_height) * log_width + match_height * log_height)
                .exp()
                .max(0.0001)
        }
        CanvasScreenMatchMode::Expand => width_scale.min(height_scale),
        CanvasScreenMatchMode::Shrink => width_scale.max(height_scale),
    };
    ((viewport_width / scale).max(1.0), (viewport_height / scale).max(1.0))
}

/// Where a canvas is drawn on the target its camera draws into, in that
/// target's pixels: the authoring rectangle while the editor frames it, the
/// camera's part of its render texture when it draws into one, and the
/// camera's part of the window for `ScreenSpaceCamera` or `CameraFrame`
/// overlays. A full-window overlay reports `None`.
pub fn canvas_screen_rect(state: &MountedUIInstance, frame_context: &UIFrameContext) -> Option<[i32; 4]> {
    let authoring_rect =
        authoring_screen_camera_target(state, frame_context.authoring_preview.as_ref()).map(|target| target.rect);
    if authoring_rect.is_none()
        && let Some(([width, height], viewport)) = screen_camera_texture_for_state(state, frame_context)
    {
        if width == 0 || height == 0 {
            return None;
        }
        return screen_space_rect(state, width as f32, height as f32, 1.0, None, Some(viewport));
    }
    let (width, height) = frame_context.window_sizes.get(&state.target_window).copied()?;
    screen_space_rect(
        state,
        width,
        height,
        frame_context.window_scale(state.target_window),
        authoring_rect,
        screen_camera_viewport_for_state(state, frame_context),
    )
}

pub fn screen_space_rect(
    state: &MountedUIInstance,
    viewport_width: f32,
    viewport_height: f32,
    scale_factor: f32,
    authoring_rect: Option<[i32; 4]>,
    runtime_viewport: Option<[f32; 4]>,
) -> Option<[i32; 4]> {
    if let Some([x, y, width, height]) = authoring_rect {
        return (width > 0 && height > 0).then_some([x, y, width, height]);
    }
    if canvas_uses_camera_viewport(state) {
        return runtime_viewport.map(|[x, y, width, height]| {
            [
                (x * viewport_width * scale_factor).round() as i32,
                (y * viewport_height * scale_factor).round() as i32,
                (width * viewport_width * scale_factor).round().max(1.0) as i32,
                (height * viewport_height * scale_factor).round().max(1.0) as i32,
            ]
        });
    }
    None
}
