use std::collections::HashMap;

use acacia_ecs::World;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_paint::UiScreenCameraAuthoringPreview;
use acacia_ui_style::{Display, Overflow, Visibility};
use acacia_window::{WindowId, PRIMARY_WINDOW_ID};
use glam::{Mat4, Quat, Vec3, Vec4};

use crate::canvas_state::{UICanvasState, UiDocumentStore, UiEventQueue, UiEventType};
use crate::dom::DomTree;

pub use super::controls::UiTextEditKeys;
use super::controls::{
    self, control_kind, is_within_disabled_control, nearest_interactive_control, ControlKind,
};
use super::{
    authoring_screen_camera_target, canvas_layout_size, push_ui_event,
    screen_camera_viewport_for_state, ui_frame_context_ptr,
};

/// Explicit input facts for driving one [`UICanvasState`] without an ECS
/// [`World`]. This is a presentation/runtime seam only: it mutates the mounted
/// in-memory DOM exactly like [`ui_input_system`] and never writes authored
/// source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiCanvasInputFrame {
    /// Pointer position in canvas layout coordinates. `None` means the pointer
    /// does not currently project into this canvas and therefore hits nothing.
    pub canvas_position: Option<[f32; 2]>,
    /// Position copied into emitted events. Normally this equals
    /// `canvas_position`; adapters may retain their native/window coordinate
    /// here when `canvas_position` is `None` so pointer-exit events preserve the
    /// legacy event payload.
    pub event_position: [f32; 2],
    /// Whether any pointer button is held after applying this frame's edges.
    pub pointer_held: bool,
    /// Button pressed this frame, encoded identically to
    /// [`crate::canvas_state::UiEvent::button`].
    pub pointer_down: Option<u8>,
    /// Button released this frame, encoded identically to
    /// [`crate::canvas_state::UiEvent::button`].
    pub pointer_up: Option<u8>,
    /// Mouse-wheel/trackpad delta for this frame.
    pub wheel_delta: [f32; 2],
    /// Committed printable text for a focused native `<input>`.
    pub committed_text: String,
    /// Navigation and deletion keys that fired this frame.
    pub edit_keys: UiTextEditKeys,
}

impl UiCanvasInputFrame {
    /// Start a frame whose pointer projects to `canvas_position`.
    pub fn at(canvas_position: [f32; 2]) -> Self {
        Self {
            canvas_position: Some(canvas_position),
            event_position: canvas_position,
            ..Self::default()
        }
    }
}

/// Drive one mounted canvas from explicit canvas-local input facts.
///
/// The dispatcher owns the same hover/press/focus/pseudo-state, native-control,
/// scroll, style-resolution, and event semantics as [`ui_input_system`]. It is
/// public so an offscreen or editor presentation host can reuse those runtime
/// semantics without manufacturing an [`acacia_input::InputResource`] or a
/// window. Authored HTML remains immutable.
pub fn dispatch_ui_canvas_input(
    canvas: acacia_core::Entity,
    state: &mut UICanvasState,
    frame: &UiCanvasInputFrame,
    event_queue: &mut UiEventQueue,
    time_secs: f64,
) {
    let mut transition_empty_nodes = Vec::new();
    dispatch_ui_canvas_input_with_scratch(
        canvas,
        state,
        frame,
        event_queue as *mut UiEventQueue,
        time_secs,
        &mut transition_empty_nodes,
    );
}

fn dispatch_ui_canvas_input_with_scratch(
    canvas: acacia_core::Entity,
    state: &mut UICanvasState,
    frame: &UiCanvasInputFrame,
    event_queue_ptr: *mut UiEventQueue,
    time_secs: f64,
    transition_empty_nodes: &mut Vec<u32>,
) {
    if let Some(focused) = state.focused_node {
        if is_within_disabled_control(&state.dom, focused) {
            state.focused_node = None;
            state.caret = 0;
            state.dom.mark_dirty(focused, DirtyFlags::PAINT_DIRTY);
        }
    }

    let hovered_node = frame
        .canvas_position
        .and_then(|position| hit_test_canvas_at(state, position));
    let disabled_target = hovered_node
        .map(|target| is_within_disabled_control(&state.dom, target))
        .unwrap_or(false);
    if state.hovered_node != hovered_node {
        if let Some(previous) = state.hovered_node {
            push_ui_event(
                event_queue_ptr,
                UiEventType::PointerExit,
                canvas,
                previous,
                frame.event_position,
                [0.0, 0.0],
                0,
            );
        }
        if let Some(current) = hovered_node {
            push_ui_event(
                event_queue_ptr,
                UiEventType::PointerEnter,
                canvas,
                current,
                frame.event_position,
                [0.0, 0.0],
                0,
            );
        }
        state.hovered_node = hovered_node;
    }

    if !disabled_target {
        if let (Some(button), Some(target)) = (frame.pointer_down, hovered_node) {
            state.pressed_node = Some(target);
            push_ui_event(
                event_queue_ptr,
                UiEventType::PointerDown,
                canvas,
                target,
                frame.event_position,
                [0.0, 0.0],
                button,
            );
        }
    }

    // Native control focus: a pointer press focuses a text input, and a press
    // anywhere else (another control, or empty space) blurs.
    if frame.pointer_down.is_some() && !disabled_target {
        let focus_target = hovered_node
            .and_then(|hovered| nearest_interactive_control(&state.dom, hovered))
            .filter(|&idx| {
                control_kind(&state.dom.nodes[idx as usize]) == Some(ControlKind::TextInput)
            });
        if state.focused_node != focus_target {
            if let Some(previous) = state.focused_node {
                state.dom.mark_dirty(previous, DirtyFlags::PAINT_DIRTY);
            }
            if let Some(next) = focus_target {
                state.caret = state.dom.nodes[next as usize]
                    .text_content
                    .as_deref()
                    .map(|text| text.chars().count())
                    .unwrap_or(0);
                state.dom.mark_dirty(next, DirtyFlags::PAINT_DIRTY);
            }
            state.focused_node = focus_target;
        }
    }

    // Native slider drag: pointer capture remains on the pressed node while a
    // button is held, even when the pointer leaves the slider's layout rect.
    if frame.pointer_held {
        if let Some(pressed) = state.pressed_node {
            if !is_within_disabled_control(&state.dom, pressed) {
                if let Some(slider) =
                    nearest_interactive_control(&state.dom, pressed).filter(|&idx| {
                        control_kind(&state.dom.nodes[idx as usize]) == Some(ControlKind::Slider)
                    })
                {
                    if let Some(position) = frame.canvas_position {
                        controls::set_slider_value_from_pointer(state, slider, position[0]);
                    }
                }
            }
        }
    }

    if let Some(button) = frame.pointer_up {
        if let Some(target) = state.pressed_node {
            if !is_within_disabled_control(&state.dom, target) {
                push_ui_event(
                    event_queue_ptr,
                    UiEventType::PointerUp,
                    canvas,
                    target,
                    frame.event_position,
                    [0.0, 0.0],
                    button,
                );
                if hovered_node == Some(target) {
                    push_ui_event(
                        event_queue_ptr,
                        UiEventType::Click,
                        canvas,
                        target,
                        frame.event_position,
                        [0.0, 0.0],
                        button,
                    );
                    // Native toggle state is runtime-only. STYLE_DIRTY makes
                    // `:checked` resolve immediately on the mounted DOM.
                    if let Some(control) = nearest_interactive_control(&state.dom, target) {
                        if control_kind(&state.dom.nodes[control as usize])
                            == Some(ControlKind::Toggle)
                        {
                            let checked = state.dom.nodes[control as usize].is_checked();
                            state.dom.nodes[control as usize]
                                .set_attribute("checked", if checked { "false" } else { "true" });
                            state.dom.mark_dirty(
                                control,
                                DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY,
                            );
                        }
                    }
                }
            }
        }
        state.pressed_node = None;
    }

    // Native text editing applies committed characters and edit keys to the
    // focused input's runtime text/caret.
    if let Some(focused) = state.focused_node {
        let is_editable = control_kind(&state.dom.nodes[focused as usize])
            == Some(ControlKind::TextInput)
            && !state.dom.nodes[focused as usize].is_disabled();
        if is_editable && (!frame.committed_text.is_empty() || frame.edit_keys.any()) {
            let text = state.dom.nodes[focused as usize]
                .text_content
                .clone()
                .unwrap_or_default();
            let (new_text, new_caret) = controls::apply_text_edit(
                &text,
                state.caret,
                &frame.committed_text,
                frame.edit_keys,
            );
            if new_text != text {
                state.dom.nodes[focused as usize].text_content = Some(new_text);
                state.caret = new_caret;
                state
                    .dom
                    .mark_dirty(focused, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
            } else if new_caret != state.caret {
                state.caret = new_caret;
                state.dom.mark_dirty(focused, DirtyFlags::PAINT_DIRTY);
            }
        }
    }

    for i in 0..state.dom.nodes.len() {
        let idx = i as u32;
        let mut new_state = acacia_ui_style::PseudoState::empty();

        if hovered_node == Some(idx) {
            new_state |= acacia_ui_style::PseudoState::HOVER;
        }
        if frame.pointer_held && state.pressed_node == Some(idx) {
            new_state |= acacia_ui_style::PseudoState::ACTIVE;
        }
        if state.focused_node == Some(idx) {
            new_state |= acacia_ui_style::PseudoState::FOCUS;
        }

        if state.dom.nodes[i].pseudo_state != new_state {
            state.dom.nodes[i].pseudo_state = new_state;
            state.dom.mark_dirty(idx, DirtyFlags::STYLE_DIRTY);
        }
    }

    if let Some(hovered) = hovered_node {
        if frame.wheel_delta[0] != 0.0 || frame.wheel_delta[1] != 0.0 {
            if let Some(target_idx) = find_scrollable_ancestor(state, hovered) {
                apply_scroll(state, target_idx, frame.wheel_delta);
                push_ui_event(
                    event_queue_ptr,
                    UiEventType::Scroll,
                    canvas,
                    target_idx,
                    frame.event_position,
                    frame.wheel_delta,
                    0,
                );
            }
        }
    }

    // Pseudo-classes and native attributes change after the regular style pass;
    // resolve them now so the interaction paints in this same frame.
    super::style::resolve_styles_for_canvas(state, time_secs);
    super::style::tick_transitions_for_canvas(state, time_secs, transition_empty_nodes);
}

#[allow(clippy::too_many_arguments)]
fn hit_test_node(
    dom: &DomTree,
    layout_tree: &LayoutTree,
    idx: u32,
    origin_x: f32,
    origin_y: f32,
    mx: f32,
    my: f32,
    hovered_node: &mut Option<u32>,
) {
    let node = &dom.nodes[idx as usize];
    if node.computed_style.display == Display::None {
        return;
    }

    let (node_x, node_y) = if let Some(taffy_id) = node.taffy_node {
        let layout = layout_tree.layout(taffy_id);
        let x = origin_x + layout.x;
        let y = origin_y + layout.y;
        // `visibility: hidden` elements are not hit-testable, matching CSS.
        // Because visibility inherits, a hidden subtree is non-interactive by
        // default, yet a `visibility: visible` descendant (its own computed
        // value) still tests as a hit -- so this gates the node itself while
        // recursion below keeps evaluating children.
        if node.computed_style.pointer_events != acacia_ui_style::PointerEvents::None
            && node.computed_style.visibility != Visibility::Hidden
            && mx >= x
            && mx <= x + layout.width
            && my >= y
            && my <= y + layout.height
        {
            *hovered_node = Some(idx);
        }
        (x, y)
    } else {
        (origin_x, origin_y)
    };

    super::for_each_child_in_paint_order(dom, idx, |child_idx| {
        hit_test_node(
            dom,
            layout_tree,
            child_idx,
            node_x,
            node_y,
            mx,
            my,
            hovered_node,
        );
    });
}

pub fn hit_test_canvas_at(state: &UICanvasState, canvas_position: [f32; 2]) -> Option<u32> {
    let mut hovered_node = None;
    hit_test_node(
        &state.dom,
        &state.layout_tree,
        state.dom.root,
        0.0,
        0.0,
        canvas_position[0],
        canvas_position[1],
        &mut hovered_node,
    );
    hovered_node
}

pub fn canvas_position_from_window(
    world: &World,
    state: &UICanvasState,
    window_position: [f32; 2],
) -> Option<[f32; 2]> {
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let frame_context = unsafe { &*frame_context_ptr };
    if state.render_mode == crate::canvas::RenderMode::WorldSpace {
        return world_space_canvas_position(
            world,
            state,
            window_position,
            &frame_context.window_sizes,
        );
    }
    let runtime_viewport = screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
    canvas_pointer_position(
        state,
        window_position,
        &frame_context.window_sizes,
        frame_context.authoring_preview.as_ref(),
        runtime_viewport,
    )
}

fn local_from_canvas_pixels_state(state: &UICanvasState) -> Mat4 {
    let pixels_per_unit = state.pixels_per_unit.max(0.0001);
    let world_width = state.world_size[0].max(0.0001);
    let world_height = state.world_size[1].max(0.0001);
    Mat4::from_cols_array(&[
        1.0 / pixels_per_unit,
        0.0,
        0.0,
        0.0,
        0.0,
        -1.0 / pixels_per_unit,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        -world_width * 0.5,
        world_height * 0.5,
        0.0,
        1.0,
    ])
}

fn world_canvas_transform_for_hit(
    world: &World,
    state: &UICanvasState,
    view: &acacia_render::CurrentRenderView,
) -> Option<Mat4> {
    let placement = state.world_placement?;
    match view.space {
        acacia_render::RenderViewSpace::World3D => {
            let transform = world.get_component::<acacia_ecs::GlobalTransform3D>(placement)?;
            let rotation = if state.face_camera {
                view.camera_rotation
            } else {
                transform.rotation
            };
            Some(Mat4::from_scale_rotation_translation(
                transform.scale,
                rotation,
                transform.position,
            ))
        }
        acacia_render::RenderViewSpace::World2D => {
            let transform =
                world.get_component::<acacia_ecs::transform2d::GlobalTransform2D>(placement)?;
            let rotation = if state.face_camera {
                Quat::IDENTITY
            } else {
                Quat::from_rotation_z(transform.rotation)
            };
            Some(Mat4::from_scale_rotation_translation(
                Vec3::new(transform.scale.x, transform.scale.y, 1.0),
                rotation,
                Vec3::new(transform.position.x, transform.position.y, 0.0),
            ))
        }
    }
}

fn world_space_canvas_position(
    world: &World,
    state: &UICanvasState,
    window_position: [f32; 2],
    sizes: &HashMap<WindowId, (f32, f32)>,
) -> Option<[f32; 2]> {
    let view = world.get_resource::<acacia_render::CurrentRenderView>()?;
    let (viewport_width, viewport_height) = sizes.get(&state.target_window).copied()?;
    if viewport_width <= 0.0 || viewport_height <= 0.0 {
        return None;
    }

    let ndc_x = window_position[0] / viewport_width * 2.0 - 1.0;
    let ndc_y = 1.0 - window_position[1] / viewport_height * 2.0;
    let canvas_world = world_canvas_transform_for_hit(world, state, view)?;
    let canvas_to_world = canvas_world * local_from_canvas_pixels_state(state);
    let world_to_canvas = canvas_to_world.inverse();

    let world_point = match view.space {
        acacia_render::RenderViewSpace::World2D => {
            let inv = view.view_projection.inverse();
            let p = inv * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
            Vec3::new(p.x / p.w, p.y / p.w, 0.0)
        }
        acacia_render::RenderViewSpace::World3D => {
            let inv = view.view_projection.inverse();
            let near = inv * Vec4::new(ndc_x, ndc_y, -1.0, 1.0);
            let far = inv * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
            let near = Vec3::new(near.x / near.w, near.y / near.w, near.z / near.w);
            let far = Vec3::new(far.x / far.w, far.y / far.w, far.z / far.w);
            let direction = far - near;
            let plane_origin = canvas_world.transform_point3(Vec3::ZERO);
            let plane_normal = canvas_world.transform_vector3(Vec3::Z).normalize_or_zero();
            let denom = plane_normal.dot(direction);
            if denom.abs() <= 1.0e-5 {
                return None;
            }
            let t = (plane_origin - near).dot(plane_normal) / denom;
            if t < 0.0 {
                return None;
            }
            near + direction * t
        }
    };

    let canvas_point = world_to_canvas.transform_point3(world_point);
    Some([canvas_point.x, canvas_point.y])
}

pub fn hit_test_canvas_from_window(
    world: &World,
    state: &UICanvasState,
    window_position: [f32; 2],
) -> Option<u32> {
    canvas_position_from_window(world, state, window_position)
        .and_then(|canvas_position| hit_test_canvas_at(state, canvas_position))
}

pub(super) fn canvas_pointer_position(
    state: &UICanvasState,
    window_position: [f32; 2],
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UiScreenCameraAuthoringPreview>,
    runtime_viewport: Option<[f32; 4]>,
) -> Option<[f32; 2]> {
    if state.render_mode == crate::canvas::RenderMode::WorldSpace {
        return None;
    }

    let target = authoring_screen_camera_target(state, preview);
    let (viewport_width, viewport_height, viewport_x, viewport_y) = if let Some(target) = target {
        let [rect_x, rect_y, rect_width, rect_height] = target.rect;
        if rect_width <= 0 || rect_height <= 0 {
            return None;
        }

        let rect_x = rect_x as f32;
        let rect_y = rect_y as f32;
        let rect_width = rect_width as f32;
        let rect_height = rect_height as f32;
        let [window_x, window_y] = window_position;
        if window_x < rect_x
            || window_x > rect_x + rect_width
            || window_y < rect_y
            || window_y > rect_y + rect_height
        {
            return None;
        }

        let (target_width, target_height) = target.logical_target_size();
        (
            target_width,
            target_height,
            (window_x - rect_x) * target_width / rect_width,
            (window_y - rect_y) * target_height / rect_height,
        )
    } else if state.render_mode == crate::canvas::RenderMode::ScreenSpaceCamera {
        let [x, y, width, height] = runtime_viewport?;
        let (window_width, window_height) = sizes.get(&state.target_window).copied()?;
        let rect_x = x * window_width;
        let rect_y = y * window_height;
        let rect_width = width * window_width;
        let rect_height = height * window_height;
        let [window_x, window_y] = window_position;
        if window_x < rect_x
            || window_x > rect_x + rect_width
            || window_y < rect_y
            || window_y > rect_y + rect_height
        {
            return None;
        }
        (
            rect_width,
            rect_height,
            window_x - rect_x,
            window_y - rect_y,
        )
    } else {
        let (viewport_width, viewport_height) = sizes.get(&state.target_window).copied()?;
        (
            viewport_width,
            viewport_height,
            window_position[0],
            window_position[1],
        )
    };

    if viewport_width <= 0.0 || viewport_height <= 0.0 {
        return None;
    }

    let (layout_width, layout_height) = canvas_layout_size(state, viewport_width, viewport_height);
    Some([
        viewport_x * layout_width / viewport_width,
        viewport_y * layout_height / viewport_height,
    ])
}

pub fn ui_input_system(world: &mut World) {
    let time_secs = world
        .get_resource::<acacia_app::Time>()
        .map_or(0.0, |time| time.total_secs());
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let frame_context = unsafe { &*frame_context_ptr };
    let scale = frame_context
        .window_scales
        .get(&PRIMARY_WINDOW_ID)
        .copied()
        .unwrap_or(1.0);
    let (
        window_mx,
        window_my,
        any_held,
        pointer_down,
        pointer_up,
        scroll_delta,
        typed_text,
        edit_keys,
    ) = {
        let Some(input) = world.get_resource::<acacia_input::InputResource>() else {
            return;
        };
        let [raw_mx, raw_my] = input.raw_state.mouse.position;
        let mx = raw_mx / scale;
        let my = raw_my / scale;
        let held = !input.raw_state.mouse.held.is_empty();
        let pointer_down = input
            .raw_state
            .mouse
            .down_this_frame
            .iter()
            .next()
            .map(|id| id.0.min(u8::MAX as u32) as u8);
        let pointer_up = input
            .raw_state
            .mouse
            .up_this_frame
            .iter()
            .next()
            .map(|id| id.0.min(u8::MAX as u32) as u8);
        let scroll = input.raw_state.mouse.scroll_delta;
        // Native text-editing facts, reused from the shared keyboard routing
        // (not the C#-facing event queue): committed printable text plus the
        // edit keys that fired this frame.
        let typed_text = input.raw_state.keyboard.text_this_frame().to_owned();
        let key_down = |path: &str| {
            input
                .interner
                .lookup(path)
                .map(|id| {
                    input
                        .raw_state
                        .keyboard
                        .is_down(acacia_input::ControlId(id))
                })
                .unwrap_or(false)
        };
        let edit_keys = UiTextEditKeys {
            backspace: key_down("Keyboard/Backspace"),
            delete: key_down("Keyboard/Delete"),
            left: key_down("Keyboard/ArrowLeft"),
            right: key_down("Keyboard/ArrowRight"),
            home: key_down("Keyboard/Home"),
            end: key_down("Keyboard/End"),
        };
        (
            mx,
            my,
            held,
            pointer_down,
            pointer_up,
            scroll,
            typed_text,
            edit_keys,
        )
    };

    let world_space_pointer_positions = {
        let mut positions = HashMap::new();
        if let Some(store) = world.get_resource::<UiDocumentStore>() {
            for (&entity, state) in store.iter() {
                if state.render_mode == crate::canvas::RenderMode::WorldSpace {
                    positions.insert(
                        entity,
                        world_space_canvas_position(
                            world,
                            state,
                            [window_mx, window_my],
                            &frame_context.window_sizes,
                        ),
                    );
                }
            }
        }
        positions
    };

    let event_queue_ptr = world
        .get_resource_mut::<UiEventQueue>()
        .map(|queue| queue as *mut UiEventQueue)
        .unwrap_or(std::ptr::null_mut());

    // Whether any primary-window canvas ends the frame with a focused text
    // input. Drives the window's text-input (IME) enable state after the loop.
    let mut any_focused_input = false;
    let mut transition_empty_nodes = Vec::new();

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };

    let mut input_frame = UiCanvasInputFrame {
        canvas_position: None,
        event_position: [window_mx, window_my],
        pointer_held: any_held,
        pointer_down,
        pointer_up,
        wheel_delta: scroll_delta,
        committed_text: typed_text,
        edit_keys,
    };

    for (&entity, state) in store.iter_mut() {
        if state.target_window != PRIMARY_WINDOW_ID {
            continue;
        }
        let canvas_position = if state.render_mode == crate::canvas::RenderMode::WorldSpace {
            world_space_pointer_positions
                .get(&entity)
                .copied()
                .flatten()
        } else {
            canvas_pointer_position(
                state,
                [window_mx, window_my],
                &frame_context.window_sizes,
                frame_context.authoring_preview.as_ref(),
                screen_camera_viewport_for_state(state, &frame_context.camera_viewports),
            )
        };
        input_frame.canvas_position = canvas_position;
        input_frame.event_position = canvas_position.unwrap_or([window_mx, window_my]);
        dispatch_ui_canvas_input_with_scratch(
            entity,
            state,
            &input_frame,
            event_queue_ptr,
            time_secs,
            &mut transition_empty_nodes,
        );
        any_focused_input |= state.focused_node.is_some();
    }

    // Reconcile the window's text-input (IME) enable state with focus. This is
    // what makes committed characters flow to a focused input in a shipped
    // build; it is a no-op in headless tests that inject text directly. Only
    // push a command when the desired state actually differs from the current
    // one so the command queue is not spammed each frame.
    let current_text_input = world
        .get_resource::<acacia_window::Windows>()
        .and_then(|windows| windows.get(PRIMARY_WINDOW_ID))
        .map(|state| state.text_input_enabled)
        .or_else(|| {
            world
                .get_resource::<acacia_window::WindowState>()
                .map(|state| state.text_input_enabled)
        })
        .unwrap_or(false);
    if current_text_input != any_focused_input {
        if let Some(commands) = world.get_resource_mut::<acacia_window::WindowCommands>() {
            commands.set_text_input_enabled_for(PRIMARY_WINDOW_ID, any_focused_input);
        }
    }
}

/// Walk from `start` up through ancestors to find the nearest node with
/// `overflow: scroll`.
fn find_scrollable_ancestor(state: &UICanvasState, start: u32) -> Option<u32> {
    let mut current = Some(start);
    while let Some(idx) = current {
        if state.dom.nodes[idx as usize].computed_style.overflow == Overflow::Scroll {
            return Some(idx);
        }
        current = state.dom.nodes[idx as usize].parent;
    }
    None
}

/// Apply scroll delta to a scrollable node, clamping within content bounds.
fn apply_scroll(state: &mut UICanvasState, node_idx: u32, delta: [f32; 2]) {
    let node = &state.dom.nodes[node_idx as usize];
    let taffy_id = match node.taffy_node {
        Some(id) => id,
        None => return,
    };
    let layout = state.layout_tree.layout(taffy_id);
    let container_w = layout.width;
    let container_h = layout.height;

    // Sum up children content size to determine scroll bounds
    let mut content_w: f32 = 0.0;
    let mut content_h: f32 = 0.0;
    for &child_idx in &node.children {
        if let Some(child_taffy) = state.dom.nodes[child_idx as usize].taffy_node {
            let child_layout = state.layout_tree.layout(child_taffy);
            let right = child_layout.x + child_layout.width;
            let bottom = child_layout.y + child_layout.height;
            content_w = content_w.max(right);
            content_h = content_h.max(bottom);
        }
    }

    let max_scroll_x = (content_w - container_w).max(0.0);
    let max_scroll_y = (content_h - container_h).max(0.0);

    let scroll_speed = 20.0;
    let node = &mut state.dom.nodes[node_idx as usize];
    node.scroll_offset[0] =
        (node.scroll_offset[0] + delta[0] * scroll_speed).clamp(0.0, max_scroll_x);
    node.scroll_offset[1] =
        (node.scroll_offset[1] + delta[1] * scroll_speed).clamp(0.0, max_scroll_y);

    state
        .dom
        .mark_dirty(node_idx, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
}
