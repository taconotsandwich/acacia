use std::collections::HashMap;

use acacia_ecs::World;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_paint::UiScreenCameraAuthoringPreview;
use acacia_ui_style::{Display, Overflow};
use acacia_window::{WindowId, PRIMARY_WINDOW_ID};
use glam::{Mat4, Quat, Vec3, Vec4};

use crate::canvas_state::{UICanvasState, UiDocumentStore, UiEventQueue, UiEventType};
use crate::dom::DomTree;

use super::{
    authoring_screen_camera_target, canvas_layout_size, push_ui_event,
    screen_camera_viewport_for_state, ui_frame_context_ptr,
};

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
        if node.computed_style.pointer_events != acacia_ui_style::PointerEvents::None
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

    for &child_idx in &node.children {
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
    }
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
        if rect_width == 0 || rect_height == 0 {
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
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let frame_context = unsafe { &*frame_context_ptr };
    let scale = frame_context
        .window_scales
        .get(&PRIMARY_WINDOW_ID)
        .copied()
        .unwrap_or(1.0);
    let (window_mx, window_my, any_held, pointer_down, pointer_up, scroll_delta) = {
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
        (mx, my, held, pointer_down, pointer_up, scroll)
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

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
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
        let event_position = canvas_position.unwrap_or([window_mx, window_my]);

        // Hit-test: depth-first order means later (deeper) nodes overwrite earlier ones
        let hovered_node = canvas_position.and_then(|position| hit_test_canvas_at(state, position));

        if state.hovered_node != hovered_node {
            if let Some(previous) = state.hovered_node {
                push_ui_event(
                    event_queue_ptr,
                    UiEventType::PointerExit,
                    entity,
                    previous,
                    event_position,
                    [0.0, 0.0],
                    0,
                );
            }
            if let Some(current) = hovered_node {
                push_ui_event(
                    event_queue_ptr,
                    UiEventType::PointerEnter,
                    entity,
                    current,
                    event_position,
                    [0.0, 0.0],
                    0,
                );
            }
            state.hovered_node = hovered_node;
        }

        if let (Some(button), Some(target)) = (pointer_down, hovered_node) {
            state.pressed_node = Some(target);
            push_ui_event(
                event_queue_ptr,
                UiEventType::PointerDown,
                entity,
                target,
                event_position,
                [0.0, 0.0],
                button,
            );
        }

        if let Some(button) = pointer_up {
            if let Some(target) = state.pressed_node {
                push_ui_event(
                    event_queue_ptr,
                    UiEventType::PointerUp,
                    entity,
                    target,
                    event_position,
                    [0.0, 0.0],
                    button,
                );
                if hovered_node == Some(target) {
                    push_ui_event(
                        event_queue_ptr,
                        UiEventType::Click,
                        entity,
                        target,
                        event_position,
                        [0.0, 0.0],
                        button,
                    );
                }
            }
            state.pressed_node = None;
        }

        for i in 0..state.dom.nodes.len() {
            let idx = i as u32;
            let mut new_state = acacia_ui_style::PseudoState::empty();

            if hovered_node == Some(idx) {
                new_state |= acacia_ui_style::PseudoState::HOVER;
            }
            if any_held && state.pressed_node == Some(idx) {
                new_state |= acacia_ui_style::PseudoState::ACTIVE;
            }

            let node = &state.dom.nodes[i];
            if node.pseudo_state != new_state {
                let _ = node;
                state.dom.nodes[i].pseudo_state = new_state;
                state.dom.mark_dirty(idx, DirtyFlags::STYLE_DIRTY);
            }
        }

        // Scroll handling: find the scrollable ancestor of the hovered node
        // and apply the mouse wheel delta.
        if let Some(hovered) = hovered_node {
            if scroll_delta[0] != 0.0 || scroll_delta[1] != 0.0 {
                if let Some(target_idx) = find_scrollable_ancestor(state, hovered) {
                    apply_scroll(state, target_idx, scroll_delta);
                    push_ui_event(
                        event_queue_ptr,
                        UiEventType::Scroll,
                        entity,
                        target_idx,
                        event_position,
                        scroll_delta,
                        0,
                    );
                }
            }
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
