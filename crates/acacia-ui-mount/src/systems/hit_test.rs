//! Where a window point lands on a canvas, and which box it hits there.
//!
//! The pointer path and the presentation surface both ask it, so a point maps
//! onto a canvas the way the canvas is presented, and a box is hit where it is
//! drawn, inside every clip above it.

use std::collections::HashMap;

use acacia_ecs::World;
use acacia_render::{CurrentRenderView, RenderViewSpace};
use acacia_ui_layout::LayoutTree;
use acacia_ui_paint::{ClipId, ClipShape, ClipTree, UIScreenCameraAuthoringPreview};
use acacia_ui_style::{Display, PointerEvents, PseudoElement, Visibility};
use acacia_window::WindowId;
use glam::{Mat4, Vec3, Vec4};

use super::geometry::stacking::{
    BlockEntry, FloatEntry, GeneratedBoxPlacement, InlineEntry, NodePlacement, PaintScope, StackingChildContent,
    StackingContextPlan, StackingSources, Step6Entry, collect_stacking_context,
};
use super::inert::is_inert;
use super::{authoring_screen_camera_target, canvas_layout_size, screen_camera_viewport_for_state, ui_frame_context};
use crate::mounted::generated::GeneratedBoxes;
use crate::mounted::{MountedDom, MountedUIInstance};

#[derive(Clone, Copy)]
struct HitTestRect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl HitTestRect {
    /// The rectangle `[x, y, width, height]` names.
    fn of([x, y, width, height]: [f32; 4]) -> Self {
        Self {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        }
    }

    fn contains(self, point: [f32; 2]) -> bool {
        point[0] >= self.left && point[0] <= self.right && point[1] >= self.top && point[1] <= self.bottom
    }
}

struct HitTestContext<'a> {
    tree: MountedDom<'a>,
    layout_tree: &'a LayoutTree,
    inline_layout: &'a crate::canvas_state::InlineLayoutState,
    generated: &'a GeneratedBoxes,
    coverage: &'a acacia_ui_paint::UICoverageMasks,
    point: [f32; 2],
}

fn push_clip_shapes(clips: &mut ClipTree, mut parent: ClipId, shapes: &[ClipShape]) -> ClipId {
    for shape in shapes {
        parent = clips.push_shape(parent, shape.clone());
    }
    parent
}

fn hit_test_placement(
    context: &HitTestContext<'_>,
    clips: &mut ClipTree,
    sc_clip: ClipId,
    placement: &NodePlacement,
    hit: &mut impl FnMut(u32, bool),
) {
    let idx = placement.idx;
    let node = context.tree.node(idx);
    if !node.is_element() {
        return;
    }
    let Some(inverse) = placement.coordinates.transform.inverse() else {
        return;
    };
    let Some(point) = inverse.project(context.point) else {
        return;
    };
    let style = context.tree.style(idx);
    let layout = placement.coordinates.border_box;
    let border_rect = [layout.x, layout.y, layout.width, layout.height];
    let rect = HitTestRect::of(border_rect);
    let radii = super::geometry::boxes::constrained_elliptical_corner_radii(style, layout.width, layout.height);
    let in_border_box = if super::geometry::boxes::has_nonzero_radii(radii) {
        ClipShape::rounded_rect(border_rect, radii).contains(point)
    } else {
        rect.contains(point)
    };
    let fragments = context.inline_layout.fragments(idx);
    let contains_point = if fragments.is_empty() {
        in_border_box
            && crate::systems::geometry::coverage::is_opaque_at(
                context.tree,
                context.layout_tree,
                context.coverage,
                idx,
                border_rect,
                point,
            )
    } else {
        fragments.iter().any(|fragment| {
            HitTestRect::of([
                layout.x + fragment.x,
                layout.y + fragment.y,
                fragment.width,
                fragment.height,
            ])
            .contains(point)
        })
    };
    if !contains_point && !on_inline_generated_box(context, idx, layout, point) {
        return;
    }
    let node_clip = push_clip_shapes(clips, sc_clip, &placement.local_clips);
    if clips.contains(node_clip, context.point) {
        let style = context.tree.style(idx);
        hit(idx, placement.reachable && style.visibility == Visibility::Visible);
    }
}

/// Whether `point` is on an inline box the generated content of `idx` forms
/// in its lines, which hits `idx` as the rest of its content does; `layout`
/// is the box the fragments of those boxes are relative to.
fn on_inline_generated_box(context: &HitTestContext<'_>, idx: u32, layout: acacia_core::Rect, point: [f32; 2]) -> bool {
    PseudoElement::BOXES.into_iter().any(|slot| {
        context
            .inline_layout
            .inline_pseudo_style(idx, slot)
            .is_some_and(|style| style.pointer_events != PointerEvents::None && style.visibility == Visibility::Visible)
            && context
                .inline_layout
                .generated_fragments(idx, slot)
                .iter()
                .any(|fragment| {
                    HitTestRect::of([
                        layout.x + fragment.x,
                        layout.y + fragment.y,
                        fragment.width,
                        fragment.height,
                    ])
                    .contains(point)
                })
    })
}

fn hit_test_generated(
    context: &HitTestContext<'_>,
    clips: &mut ClipTree,
    sc_clip: ClipId,
    placed: &GeneratedBoxPlacement,
    hit: &mut impl FnMut(u32, bool),
) {
    let Some(box_) = context.generated.get(placed.owner, placed.slot) else {
        return;
    };
    let style = &box_.computed_style;
    if style.display == Display::None || style.visibility != Visibility::Visible {
        return;
    }
    let Some(inverse) = placed.coordinates.transform.inverse() else {
        return;
    };
    let Some(point) = inverse.project(context.point) else {
        return;
    };
    let layout = placed.coordinates.border_box;
    let border_rect = [layout.x, layout.y, layout.width, layout.height];
    let radii = super::geometry::boxes::constrained_elliptical_corner_radii(style, layout.width, layout.height);
    let in_border_box = if super::geometry::boxes::has_nonzero_radii(radii) {
        ClipShape::rounded_rect(border_rect, radii).contains(point)
    } else {
        HitTestRect::of(border_rect).contains(point)
    };
    if !in_border_box {
        return;
    }
    let mut node_clip = push_clip_shapes(clips, sc_clip, &placed.clips);
    if let Some(shape) = &placed.clip_path {
        node_clip = clips.push_shape(node_clip, shape.clone());
    }
    if clips.contains(node_clip, context.point) {
        hit(placed.owner, placed.reachable);
    }
}

fn hit_test_inline(
    context: &HitTestContext<'_>,
    clips: &mut ClipTree,
    sc_clip: ClipId,
    entry: &InlineEntry,
    hit: &mut impl FnMut(u32, bool),
) {
    match entry {
        InlineEntry::OwnerDirectText(_) | InlineEntry::TextNode(_) => {}
        InlineEntry::Generated(placed) => hit_test_generated(context, clips, sc_clip, placed, hit),
        InlineEntry::InlineElement { node, children } => {
            hit_test_placement(context, clips, sc_clip, node, hit);
            for child in children {
                hit_test_inline(context, clips, sc_clip, child, hit);
            }
        }
        InlineEntry::AtomicInline(scope) => hit_test_scope(context, clips, sc_clip, scope, hit),
    }
}

fn hit_test_scope(
    context: &HitTestContext<'_>,
    clips: &mut ClipTree,
    sc_clip: ClipId,
    scope: &PaintScope,
    hit: &mut impl FnMut(u32, bool),
) {
    hit_test_placement(context, clips, sc_clip, &scope.root, hit);
    hit_test_scope_contents(context, clips, sc_clip, scope, hit);
}

fn hit_test_scope_contents(
    context: &HitTestContext<'_>,
    clips: &mut ClipTree,
    sc_clip: ClipId,
    scope: &PaintScope,
    hit: &mut impl FnMut(u32, bool),
) {
    for block in &scope.blocks {
        match block {
            BlockEntry::Element(el) => hit_test_placement(context, clips, sc_clip, el, hit),
            BlockEntry::Generated(placed) => hit_test_generated(context, clips, sc_clip, placed, hit),
        }
    }
    for float_entry in &scope.floats {
        match float_entry {
            FloatEntry::Element(float_scope) => hit_test_scope(context, clips, sc_clip, float_scope, hit),
            FloatEntry::Generated(placed) => hit_test_generated(context, clips, sc_clip, placed, hit),
        }
    }
    for inline in &scope.inlines {
        hit_test_inline(context, clips, sc_clip, inline, hit);
    }
    for item in &scope.step6 {
        match item {
            Step6Entry::Positioned(sub) => hit_test_scope(context, clips, sc_clip, sub, hit),
            Step6Entry::StackingContext(sub) => hit_test_stacking_context(context, clips, sc_clip, sub, hit),
            Step6Entry::Generated(placed) => hit_test_generated(context, clips, sc_clip, placed, hit),
        }
    }
}

/// Walk `plan` in CSS 2.1 Appendix E 7-step paint order, handing `hit` every
/// box holding the context's point bottom-first.
fn hit_test_stacking_context(
    context: &HitTestContext<'_>,
    clips: &mut ClipTree,
    base_clip: ClipId,
    plan: &StackingContextPlan,
    hit: &mut impl FnMut(u32, bool),
) {
    let mut sc_clip = push_clip_shapes(clips, base_clip, &plan.parent_clips);
    if let Some(shape) = &plan.clip_path {
        sc_clip = clips.push_shape(sc_clip, shape.clone());
    }
    hit_test_placement(context, clips, sc_clip, &plan.scope.root, hit);
    for neg in &plan.neg_stacking {
        match &neg.content {
            StackingChildContent::Element(sub) => hit_test_stacking_context(context, clips, sc_clip, sub, hit),
            StackingChildContent::Generated(placed) => hit_test_generated(context, clips, sc_clip, placed, hit),
        }
    }
    hit_test_scope_contents(context, clips, sc_clip, &plan.scope, hit);
    for pos in &plan.pos_stacking {
        match &pos.content {
            StackingChildContent::Element(sub) => hit_test_stacking_context(context, clips, sc_clip, sub, hit),
            StackingChildContent::Generated(placed) => hit_test_generated(context, clips, sc_clip, placed, hit),
        }
    }
}

pub fn hit_test_canvas_at(state: &MountedUIInstance, canvas_position: [f32; 2]) -> Option<u32> {
    let mut hovered_node = None;
    walk_boxes_at(state, canvas_position, |idx, hittable| {
        if hittable {
            hovered_node = Some(idx);
        }
    });
    hovered_node
}

/// Whether `canvas_position` is on one of `state`'s open popups.
pub fn on_open_popup(state: &MountedUIInstance, canvas_position: [f32; 2]) -> bool {
    let view = state.view();
    let mut walked = hit_test_canvas_at(state, canvas_position);
    while let Some(node) = walked {
        if view.is_open_popup(node) {
            return true;
        }
        walked = view.parent(node);
    }
    false
}

/// Whether `popup`'s `::backdrop` accepts pointer hit-testing.
fn backdrop_is_hittable(view: MountedDom<'_>, popup: u32) -> bool {
    view.parts.get(popup, PseudoElement::Backdrop).is_none_or(|style| {
        style.display != Display::None
            && style.visibility == Visibility::Visible
            && style.pointer_events != PointerEvents::None
    })
}

/// Whether `canvas_position` lands inside `popup`'s own rendered box (or one of
/// its descendants), excluding its `::backdrop`.
pub fn on_popup_box(state: &MountedUIInstance, popup: u32, canvas_position: [f32; 2]) -> bool {
    let view = state.view();
    if !view.is_displayed(popup) {
        return false;
    }
    let context = HitTestContext {
        tree: view,
        layout_tree: &state.layout_tree,
        inline_layout: &state.inline_layout,
        generated: &state.generated,
        coverage: &state.image_coverage,
        point: canvas_position,
    };
    let sources = StackingSources {
        tree: context.tree,
        layout_tree: context.layout_tree,
        inline_layout: context.inline_layout,
        generated: Some(&state.generated),
        compositor_opacity: Some(&state.compositor_opacity),
    };
    let Some(plan) = collect_stacking_context(sources, popup, crate::systems::coordinates::ChildSpace::root(), true)
    else {
        return false;
    };
    let mut clips = ClipTree::new();
    let mut hit_box = false;
    hit_test_stacking_context(&context, &mut clips, ClipId::ROOT, &plan, &mut |_, hittable| {
        if hittable {
            hit_box = true;
        }
    });
    hit_box
}

/// Hand `hit` every box that holds `canvas_position`, bottom first. A box in
/// an inert subtree is handed as one the pointer cannot reach, so a hit falls
/// through it to what lies beneath (HTML §6.3).
pub fn walk_boxes_at(state: &MountedUIInstance, canvas_position: [f32; 2], mut reach: impl FnMut(u32, bool)) {
    let view = state.view();
    let mut hit = |node: u32, reachable: bool| reach(node, reachable && !is_inert(view, node));
    let context = HitTestContext {
        tree: state.view(),
        layout_tree: &state.layout_tree,
        inline_layout: &state.inline_layout,
        generated: &state.generated,
        coverage: &state.image_coverage,
        point: canvas_position,
    };
    let mut clips = ClipTree::new();
    let sources = || StackingSources {
        tree: context.tree,
        layout_tree: context.layout_tree,
        inline_layout: context.inline_layout,
        generated: Some(&state.generated),
        compositor_opacity: Some(&state.compositor_opacity),
    };
    if let Some(plan) = collect_stacking_context(
        sources(),
        state.root(),
        crate::systems::coordinates::ChildSpace::root(),
        true,
    ) {
        hit_test_stacking_context(&context, &mut clips, ClipId::ROOT, &plan, &mut hit);
    }
    // The open popups, over the document and over each other in the order they
    // opened. Each starts a walk of its own: a popup is placed in canvas
    // coordinates rather than in its parent's, and it is outside every clip its
    // ancestors impose, so neither an origin nor a clip carries into it. A
    // modal `<dialog>`'s `::backdrop` covers the viewport immediately behind
    // its dialog and targets the dialog element, as on the web.
    let viewport = HitTestRect::of(state.popup_viewport());
    for popup in state.popups.iter() {
        if !context.tree.is_displayed(popup.node) {
            continue;
        }
        if crate::popup::authored::has_modal_backdrop(context.tree, popup.node)
            && viewport.contains(canvas_position)
            && backdrop_is_hittable(context.tree, popup.node)
        {
            hit(popup.node, true);
        }
        if let Some(plan) = collect_stacking_context(
            sources(),
            popup.node,
            crate::systems::coordinates::ChildSpace::root(),
            true,
        ) {
            hit_test_stacking_context(&context, &mut clips, ClipId::ROOT, &plan, &mut hit);
        }
    }
}

pub fn canvas_position_from_window(
    world: &World,
    state: &MountedUIInstance,
    window_position: [f32; 2],
) -> Option<[f32; 2]> {
    let frame_context = ui_frame_context(world);
    if state.render_mode == crate::canvas::RenderMode::WorldSpace && state.mount.is_none() {
        return world_space_canvas_position(world, state, window_position, &frame_context.window_sizes);
    }
    let runtime_viewport = screen_camera_viewport_for_state(state, &frame_context);
    canvas_pointer_position(
        state,
        window_position,
        &frame_context.window_sizes,
        frame_context.authoring_preview.as_ref(),
        runtime_viewport,
    )
}

fn local_from_canvas_pixels_state(state: &MountedUIInstance) -> Mat4 {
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

pub fn world_space_canvas_position(
    world: &World,
    state: &MountedUIInstance,
    window_position: [f32; 2],
    sizes: &HashMap<WindowId, (f32, f32)>,
) -> Option<[f32; 2]> {
    let view = world.get_resource::<CurrentRenderView>()?;
    let (viewport_width, viewport_height) = sizes.get(&state.target_window).copied()?;
    if viewport_width <= 0.0 || viewport_height <= 0.0 {
        return None;
    }

    let ndc_x = window_position[0] / viewport_width * 2.0 - 1.0;
    let ndc_y = 1.0 - window_position[1] / viewport_height * 2.0;
    let canvas_world =
        acacia_ui_paint::ui_canvas_world_transform(world, state.world_placement?, state.face_camera, &view)?;
    let canvas_to_world = canvas_world * local_from_canvas_pixels_state(state);
    let world_to_canvas = canvas_to_world.inverse();

    let world_point = match view.space {
        RenderViewSpace::World2D => {
            let inv = view.view_projection.inverse();
            let p = inv * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
            Vec3::new(p.x / p.w, p.y / p.w, 0.0)
        }
        RenderViewSpace::World3D => {
            let inv = view.view_projection.inverse();
            let near = inv * Vec4::new(ndc_x, ndc_y, -1.0, 1.0);
            let far = inv * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
            let near = Vec3::new(near.x / near.w, near.y / near.w, near.z / near.w);
            let far = Vec3::new(far.x / far.w, far.y / far.w, far.z / far.w);
            let direction = far - near;
            return intersect_world_ray_canvas(canvas_world, world_to_canvas, near, direction);
        }
    };

    let canvas_point = world_to_canvas.transform_point3(world_point);
    Some([canvas_point.x, canvas_point.y])
}

/// Projects a 3D world-space pointer ray onto a world-space canvas plane.
pub fn world_space_canvas_ray_position(
    world: &World,
    state: &MountedUIInstance,
    origin: [f32; 3],
    direction: [f32; 3],
) -> Option<[f32; 2]> {
    if state.render_mode != crate::canvas::RenderMode::WorldSpace || state.mount.is_some() {
        return None;
    }
    let placement = state.world_placement?;
    let view = world
        .get_resource::<CurrentRenderView>()
        .map(|view| *view)
        .unwrap_or_else(|| {
            CurrentRenderView::new(
                None,
                RenderViewSpace::World3D,
                Mat4::IDENTITY,
                glam::Quat::IDENTITY,
                None,
            )
        });
    let canvas_world = acacia_ui_paint::ui_canvas_world_transform(world, placement, state.face_camera, &view)?;
    let canvas_to_world = canvas_world * local_from_canvas_pixels_state(state);
    let world_to_canvas = canvas_to_world.inverse();
    let dir = Vec3::from_array(direction);
    if dir.length_squared() <= 1.0e-8 {
        return None;
    }
    let point = intersect_world_ray_canvas(canvas_world, world_to_canvas, Vec3::from_array(origin), dir)?;
    let width = state.world_size[0].max(0.0001) * state.pixels_per_unit.max(0.0001);
    let height = state.world_size[1].max(0.0001) * state.pixels_per_unit.max(0.0001);
    ((0.0..=width).contains(&point[0]) && (0.0..=height).contains(&point[1])).then_some(point)
}

fn intersect_world_ray_canvas(
    canvas_world: Mat4,
    world_to_canvas: Mat4,
    origin: Vec3,
    direction: Vec3,
) -> Option<[f32; 2]> {
    let plane_origin = canvas_world.transform_point3(Vec3::ZERO);
    let plane_normal = canvas_world.transform_vector3(Vec3::Z).normalize_or_zero();
    let denom = plane_normal.dot(direction);
    if denom.abs() <= 1.0e-5 {
        return None;
    }
    let t = (plane_origin - origin).dot(plane_normal) / denom;
    if t < 0.0 {
        return None;
    }
    let world_point = origin + direction * t;
    let canvas_point = world_to_canvas.transform_point3(world_point);
    Some([canvas_point.x, canvas_point.y])
}

pub fn hit_test_canvas_from_window(world: &World, state: &MountedUIInstance, window_position: [f32; 2]) -> Option<u32> {
    canvas_position_from_window(world, state, window_position)
        .and_then(|canvas_position| hit_test_canvas_at(state, canvas_position))
}

/// Where a canvas position is presented in its window, in logical window units:
/// the inverse of [`canvas_pointer_position`], without its bounds checks, so a
/// caret just off the viewport still reports where it would be.
///
/// A world-space canvas has no such position -- it is presented wherever the
/// camera happens to look -- and reports `None`. A mounted canvas is presented
/// where its element is.
pub fn window_position_from_canvas(
    state: &MountedUIInstance,
    canvas_position: [f32; 2],
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UIScreenCameraAuthoringPreview>,
    runtime_viewport: Option<[f32; 4]>,
) -> Option<[f32; 2]> {
    if let Some(mount) = &state.mount {
        return Some(mount.placement?.to_window?.apply(canvas_position));
    }
    if state.render_mode == crate::canvas::RenderMode::WorldSpace {
        return None;
    }

    let target = authoring_screen_camera_target(state, preview);
    // `viewport` is the surface the canvas lays out against; `rect` is where
    // that surface is presented in the window. They differ only when a camera
    // or an authoring preview scales the one into the other.
    let (viewport_width, viewport_height, rect) = if let Some(target) = target {
        let [rect_x, rect_y, rect_width, rect_height] = target.rect;
        if rect_width <= 0 || rect_height <= 0 {
            return None;
        }
        let (target_width, target_height) = target.logical_target_size();
        (
            target_width,
            target_height,
            [rect_x as f32, rect_y as f32, rect_width as f32, rect_height as f32],
        )
    } else if state.render_mode == crate::canvas::RenderMode::ScreenSpaceCamera {
        let [x, y, width, height] = runtime_viewport?;
        let (window_width, window_height) = sizes.get(&state.target_window).copied()?;
        let rect = [
            x * window_width,
            y * window_height,
            width * window_width,
            height * window_height,
        ];
        (rect[2], rect[3], rect)
    } else {
        let (viewport_width, viewport_height) = sizes.get(&state.target_window).copied()?;
        (
            viewport_width,
            viewport_height,
            [0.0, 0.0, viewport_width, viewport_height],
        )
    };

    if viewport_width <= 0.0 || viewport_height <= 0.0 {
        return None;
    }
    let (layout_width, layout_height) = canvas_layout_size(state, viewport_width, viewport_height);
    if layout_width <= 0.0 || layout_height <= 0.0 {
        return None;
    }
    Some([
        rect[0] + canvas_position[0] * rect[2] / layout_width,
        rect[1] + canvas_position[1] * rect[3] / layout_height,
    ])
}

pub fn canvas_pointer_position(
    state: &MountedUIInstance,
    window_position: [f32; 2],
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UIScreenCameraAuthoringPreview>,
    runtime_viewport: Option<[f32; 4]>,
) -> Option<[f32; 2]> {
    // A mounted canvas is the content box of its element, wherever that is on
    // the window, and its popups, which are the window's. A point outside both
    // is not on it.
    if let Some(mount) = &state.mount {
        let placement = mount.placement?;
        let [x, y] = placement.to_window?.inverse()?.project(window_position)?;
        let [width, height] = placement.size;
        let inside = (0.0..=width).contains(&x) && (0.0..=height).contains(&y);
        return (inside || on_open_popup(state, [x, y])).then_some([x, y]);
    }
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
        if window_x < rect_x || window_x > rect_x + rect_width || window_y < rect_y || window_y > rect_y + rect_height {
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
        if window_x < rect_x || window_x > rect_x + rect_width || window_y < rect_y || window_y > rect_y + rect_height {
            return None;
        }
        (rect_width, rect_height, window_x - rect_x, window_y - rect_y)
    } else {
        let (viewport_width, viewport_height) = sizes.get(&state.target_window).copied()?;
        (viewport_width, viewport_height, window_position[0], window_position[1])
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

#[cfg(test)]
#[path = "../tests/systems/hit_test_ray.rs"]
mod ray_tests;
