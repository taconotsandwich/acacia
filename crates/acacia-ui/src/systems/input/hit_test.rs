use super::frame::PointerFrames;
use super::*;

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
        point[0] >= self.left
            && point[0] <= self.right
            && point[1] >= self.top
            && point[1] <= self.bottom
    }
}

struct HitTestContext<'a> {
    tree: MountedDom<'a>,
    layout_tree: &'a LayoutTree,
    inline_layout: &'a crate::canvas_state::InlineLayoutState,
    coverage: &'a acacia_ui_paint::UiCoverageMasks,
    point: [f32; 2],
}

#[derive(Clone, Copy)]
struct HitTestWalkState {
    /// The space this node's box is measured in, and how that space reaches
    /// the canvas the pointer was reported in.
    space: crate::systems::coordinates::ChildSpace,
    /// The clip this node is under, in the walk's own [`ClipTree`]. Paint
    /// batches name a clip the same way, so a pointer is stopped by exactly
    /// what the screen cut away. Clips of differently transformed ancestors
    /// have no common space other than the canvas, which is why the tree is
    /// built there.
    clip: ClipId,
    /// Whether anything at this depth may be hit at all, which is what every
    /// box above decided about what it contains. `pointer-events` does not
    /// inherit, so this is how a box's answer reaches its descendants.
    reachable: bool,
}

/// Walk `idx`'s subtree in paint order, handing `hit` every element whose box
/// holds the context's point where it is drawn and inside every clip above it,
/// and whether a pointer there may hit that box.
fn hit_test_node(
    context: &HitTestContext<'_>,
    idx: u32,
    walk_state: HitTestWalkState,
    clips: &mut ClipTree,
    hit: &mut impl FnMut(u32, bool),
) {
    let node = context.tree.node(idx);
    let style = context.tree.style(idx);
    if style.display == Display::None {
        return;
    }

    let (child_space, placement, node_clip) = if let Some(coordinates) =
        crate::systems::coordinates::node_coordinates(
            context.tree,
            context.layout_tree,
            context.inline_layout,
            idx,
            walk_state.space,
        ) {
        // The pointer is one point and the boxes are many, so the point is
        // mapped back into the space they are measured in rather than every
        // box being mapped forward into the canvas. A subtree whose transform
        // has flattened it onto a line covers nothing and is not pointed at.
        // Under a tilt the mapping is the pointer's ray meeting the box's
        // plane, and a ray that meets it only behind the eye hits nothing of
        // it; a box turned away with its back hidden has already collapsed.
        let Some(inverse) = coordinates.transform.inverse() else {
            return;
        };
        let point = inverse.project(context.point);
        let layout = coordinates.border_box;
        // A clip path cuts the box itself, so the box is only reached inside
        // the shape it states -- the same shape paint pushed before drawing it.
        let node_clip = match crate::systems::geometry::clip_path::clip_path_shape(
            style,
            [layout.x, layout.y, layout.width, layout.height],
        ) {
            Some(shape) => clips.push_shape(walk_state.clip, shape),
            None => walk_state.clip,
        };
        let rect = HitTestRect::of([layout.x, layout.y, layout.width, layout.height]);
        let fragments = context.inline_layout.fragments(idx);
        let contains_point = point.is_some_and(|point| {
            if fragments.is_empty() {
                return rect.contains(point)
                    && crate::systems::geometry::coverage::is_opaque_at(
                        context.tree,
                        context.coverage,
                        idx,
                        [layout.x, layout.y, layout.width, layout.height],
                        point,
                    );
            }
            fragments.iter().any(|fragment| {
                HitTestRect::of([
                    layout.x + fragment.x,
                    layout.y + fragment.y,
                    fragment.width,
                    fragment.height,
                ])
                .contains(point)
            })
        });
        // `visibility: hidden` elements are not hit-testable, matching CSS.
        // Because visibility inherits, a hidden subtree is non-interactive by
        // default, yet a `visibility: visible` descendant (its own computed
        // value) still tests as a hit -- so this gates the node itself while
        // recursion below keeps evaluating children.
        if node.is_element() && contains_point && clips.contains(node_clip, context.point) {
            hit(
                idx,
                walk_state.reachable
                    && style.pointer_events.hits_box()
                    && style.visibility != Visibility::Hidden,
            );
        }
        (
            crate::systems::coordinates::ChildSpace::from(coordinates),
            Some(coordinates),
            node_clip,
        )
    } else {
        (walk_state.space, None, walk_state.clip)
    };

    // The clip a box confines its descendants to comes from the used overflow
    // of both axes, the same rectangle paint scissors to, so a box that clips
    // one axis alone still hits through the other. It is stated in the box's
    // own space and then mapped, so a transformed box clips where it is drawn
    // -- to the bounds of that clip, which is exactly what the scissor cuts.
    let clip_box = placement.and_then(|coordinates| {
        let layout = coordinates.border_box;
        let local = style
            .overflow()
            .clip_box([layout.x, layout.y, layout.width, layout.height])?;
        Some(coordinates.transform.map_rect(local))
    });
    let descendant_clip = match clip_box {
        Some(rect) => clips.push_rect(node_clip, rect),
        None => node_clip,
    };

    // What this box says about what it contains, narrowed by what the boxes
    // above it already said: a subtree nothing may reach stays unreachable
    // however its own boxes are authored.
    let reachable = walk_state.reachable && style.pointer_events.hits_children();
    crate::systems::for_each_child_in_paint_order(context.tree, idx, |child_idx| {
        // A projected child is tested after the document is, for the same
        // reason it is drawn after it: it is over everything here, so the last
        // answer has to be able to be its.
        if context.tree.is_open_popup(child_idx) {
            return;
        }
        hit_test_node(
            context,
            child_idx,
            HitTestWalkState {
                space: child_space,
                clip: descendant_clip,
                reachable,
            },
            clips,
            hit,
        );
    });
}

pub fn hit_test_canvas_at(state: &MountedUiInstance, canvas_position: [f32; 2]) -> Option<u32> {
    let mut hovered_node = None;
    walk_boxes_at(state, canvas_position, |idx, hittable| {
        if hittable {
            hovered_node = Some(idx);
        }
    });
    hovered_node
}

/// Whether `canvas_position` is on one of `state`'s open popups.
pub(in crate::systems) fn on_open_popup(
    state: &MountedUiInstance,
    canvas_position: [f32; 2],
) -> bool {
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

/// Whether a release at `canvas_position` lets go inside what `pressed` is
/// part of, [`super::reduce::click_owner`], on the layout pointers are hit
/// tested against: its box where it is drawn, cut by every clip above it,
/// whatever is drawn over it there.
pub(super) fn release_lands(
    state: &MountedUiInstance,
    pressed: u32,
    canvas_position: [f32; 2],
) -> bool {
    let owner = super::reduce::click_owner(state.view(), pressed);
    let mut holds = false;
    walk_boxes_at(state, canvas_position, |idx, _| holds |= idx == owner);
    holds
}

/// Hand `hit` every box that holds `canvas_position`, bottom first.
fn walk_boxes_at(
    state: &MountedUiInstance,
    canvas_position: [f32; 2],
    mut hit: impl FnMut(u32, bool),
) {
    let context = HitTestContext {
        tree: state.view(),
        layout_tree: &state.layout_tree,
        inline_layout: &state.inline_layout,
        coverage: &state.image_coverage,
        point: canvas_position,
    };
    let root = HitTestWalkState {
        space: crate::systems::coordinates::ChildSpace::root(),
        clip: ClipId::ROOT,
        reachable: true,
    };
    let mut clips = ClipTree::new();
    hit_test_node(&context, state.root(), root, &mut clips, &mut hit);
    // The open popups, over the document and over each other in the order they
    // opened. Each starts a walk of its own: a popup is placed in canvas
    // coordinates rather than in its parent's, and it is outside every clip its
    // ancestors impose, so neither an origin nor a clip carries into it. The
    // walk reaches the last popup last, so the topmost one is the last answer.
    for popup in state.popups.iter() {
        if !context.tree.is_displayed(popup.node) {
            continue;
        }
        hit_test_node(&context, popup.node, root, &mut clips, &mut hit);
    }
}

pub fn canvas_position_from_window(
    world: &World,
    state: &MountedUiInstance,
    window_position: [f32; 2],
) -> Option<[f32; 2]> {
    let frame_context = ui_frame_context(world);
    if state.render_mode == crate::canvas::RenderMode::WorldSpace && state.mount.is_none() {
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

fn local_from_canvas_pixels_state(state: &MountedUiInstance) -> Mat4 {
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

/// Where each pointer lands on every world-space canvas among `canvases`.
///
/// A world-space canvas is placed in the scene rather than over the window, so
/// a pointer reaches it by a raycast through the placement. The cast reads the
/// world, so it is answered before the document store is borrowed out for the
/// frame, and a canvas drawn over the window is absent from the answer.
pub(super) fn world_space_pointer_positions(
    world: &World,
    frame_context: &UiFrameContext,
    pointers: &PointerFrames,
    canvases: &[acacia_core::Entity],
) -> HashMap<acacia_core::Entity, Vec<Option<[f32; 2]>>> {
    let mut positions: HashMap<acacia_core::Entity, Vec<Option<[f32; 2]>>> = HashMap::new();
    let Some(store) = world.get_resource::<UiDocumentStore>() else {
        return positions;
    };
    for &entity in canvases {
        let Some(state) = store.get(entity) else {
            continue;
        };
        // A mounted canvas is placed wherever its element is, never in the
        // scene.
        if state.render_mode != crate::canvas::RenderMode::WorldSpace || state.mount.is_some() {
            continue;
        }
        positions.insert(
            entity,
            pointers
                .all()
                .iter()
                .map(|pointer| {
                    world_space_canvas_position(
                        world,
                        state,
                        pointer.position,
                        &frame_context.window_sizes,
                    )
                    .filter(|_| !pointer.away)
                })
                .collect(),
        );
    }
    positions
}

/// Where each pointer is in `state`'s canvas space, in the order the frame
/// reports them, or `None` for one that is over nothing there. A world-space
/// canvas reads the raycast `world_space` answered for it before the store was
/// borrowed out; a canvas drawn over the window maps the window position.
pub(super) fn canvas_pointer_positions(
    state: &MountedUiInstance,
    frame_context: &UiFrameContext,
    pointers: &PointerFrames,
    world_space: Option<&[Option<[f32; 2]>]>,
) -> Vec<Option<[f32; 2]>> {
    if state.render_mode == crate::canvas::RenderMode::WorldSpace {
        return world_space
            .map(|positions| positions.to_vec())
            .unwrap_or_default();
    }
    let viewport = screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
    pointers
        .all()
        .iter()
        .map(|pointer| {
            canvas_pointer_position(
                state,
                pointer.position,
                &frame_context.window_sizes,
                frame_context.authoring_preview.as_ref(),
                viewport,
            )
            .filter(|_| !pointer.away)
        })
        .collect()
}

pub(super) fn world_space_canvas_position(
    world: &World,
    state: &MountedUiInstance,
    window_position: [f32; 2],
    sizes: &HashMap<WindowId, (f32, f32)>,
) -> Option<[f32; 2]> {
    let view = acacia_ui_paint::current_ui_view_projection(world)?;
    let (viewport_width, viewport_height) = sizes.get(&state.target_window).copied()?;
    if viewport_width <= 0.0 || viewport_height <= 0.0 {
        return None;
    }

    let ndc_x = window_position[0] / viewport_width * 2.0 - 1.0;
    let ndc_y = 1.0 - window_position[1] / viewport_height * 2.0;
    let canvas_world = acacia_ui_paint::ui_canvas_world_transform(
        world,
        state.world_placement?,
        state.face_camera,
        &view,
    )?;
    let canvas_to_world = canvas_world * local_from_canvas_pixels_state(state);
    let world_to_canvas = canvas_to_world.inverse();

    let world_point = match view.space {
        UiViewSpace::World2D => {
            let inv = view.view_projection.inverse();
            let p = inv * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
            Vec3::new(p.x / p.w, p.y / p.w, 0.0)
        }
        UiViewSpace::World3D => {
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
    state: &MountedUiInstance,
    window_position: [f32; 2],
) -> Option<u32> {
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
pub(in crate::systems) fn window_position_from_canvas(
    state: &MountedUiInstance,
    canvas_position: [f32; 2],
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UiScreenCameraAuthoringPreview>,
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
            [
                rect_x as f32,
                rect_y as f32,
                rect_width as f32,
                rect_height as f32,
            ],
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

pub(in crate::systems) fn canvas_pointer_position(
    state: &MountedUiInstance,
    window_position: [f32; 2],
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UiScreenCameraAuthoringPreview>,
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

/// Whether `node` is still an element input may be addressed to: in the tree
/// the interaction started on, and not inside a disabled control.
///
/// A pointer keeps driving one interaction across frames, and the document may
/// change under it. This is what a retained interaction asks before it reports
/// anything to the element it remembered.
pub(super) fn node_accepts_input(state: &MountedUiInstance, node: u32) -> bool {
    (node as usize) < state.node_count() && !is_within_disabled_control(state.view(), node)
}
