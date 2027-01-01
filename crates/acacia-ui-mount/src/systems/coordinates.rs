use acacia_core::{Entity, Rect};
use acacia_ui_layout::LayoutTree;
use acacia_ui_style::{
    BackfaceVisibility, ComputedStyle, Display, LengthPercentageAuto, Overflow, Position, Transform,
};

use crate::canvas_state::InlineLayoutState;
use crate::ecs_dom::UITreeView;

/// Where one laid-out DOM node is, and how its subtree reaches canvas space.
///
/// A node's own border box is positioned in its parent's child-content space.
/// Its scroll offset applies only to the coordinate space handed to children,
/// so the node and its overflow clip remain stationary while descendants move.
///
/// `border_box` and `child_origin` are in the space the node is laid out in,
/// and `transform` maps that space into canvas space. The two are kept apart
/// because layout knows nothing about transforms: a box is laid out where its
/// ancestors put it whether or not anything above it is transformed, and only
/// what needs a canvas-space answer -- a scissor, a pointer, a focus ring, the
/// bounds a screen reader reads out -- maps at the end.
///
/// `transform` is always flat in the sense of [`Transform::flattened`]: a box
/// tilted out of its parent's plane is drawn into that plane, so its inverse
/// is the ray a pointer casts at the box, and its descendants are drawn into
/// it in turn. `perspective` is the eye this node's `perspective` puts in
/// front of its children, in the same layout space as their boxes, or the
/// identity when it puts none.
#[derive(Clone, Copy, Debug)]
pub struct NodeCoordinates {
    pub border_box: Rect,
    pub child_origin: [f32; 2],
    pub transform: Transform,
    pub(super) perspective: Transform,
}

impl NodeCoordinates {
    /// What a batch drawn in this node's own space must be mapped through,
    /// or `None` when it is drawn exactly where it was built.
    ///
    /// Every primitive a node emits is in the space the node was laid out in,
    /// so this is batch state rather than something baked into an instance:
    /// a box that only turns is never tessellated again.
    pub fn batch_transform(&self) -> Option<[f32; 16]> {
        (!self.transform.is_identity()).then(|| self.transform.matrix())
    }

    /// The canvas-space bounds of this node's border box.
    pub fn canvas_border_box(&self) -> [f32; 4] {
        self.transform.map_rect([
            self.border_box.x(),
            self.border_box.y(),
            self.border_box.width(),
            self.border_box.height(),
        ])
    }
}

/// What a parent hands its children: where their boxes are measured from, and
/// how the space those boxes live in reaches the canvas.
#[derive(Clone, Copy, Debug)]
pub struct ChildSpace {
    pub origin: [f32; 2],
    pub transform: Transform,
    /// The parent's [`NodeCoordinates::perspective`].
    pub(super) perspective: Transform,
}

impl ChildSpace {
    /// The space the canvas root's own children are laid out in.
    pub fn root() -> Self {
        Self {
            origin: [0.0, 0.0],
            transform: Transform::IDENTITY,
            perspective: Transform::IDENTITY,
        }
    }
}

impl From<NodeCoordinates> for ChildSpace {
    fn from(coordinates: NodeCoordinates) -> Self {
        Self {
            origin: coordinates.child_origin,
            transform: coordinates.transform,
            perspective: coordinates.perspective,
        }
    }
}

pub fn node_coordinates(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: Entity,
    parent: ChildSpace,
) -> Option<NodeCoordinates> {
    let style = view.try_style(idx)?;
    if style.display == acacia_ui_style::Display::Contents {
        return Some(NodeCoordinates {
            border_box: acacia_core::engine::rect(parent.origin[0], parent.origin[1], 0.0, 0.0),
            child_origin: parent.origin,
            transform: parent.transform,
            perspective: parent.perspective,
        });
    }
    let layout = inline_layout
        .node_box(idx)
        .or_else(|| view.taffy_node(idx).map(|node| layout_tree.layout(node)))?;
    Some(placed_coordinates(
        view,
        layout_tree,
        inline_layout,
        idx,
        layout,
        parent,
    ))
}

pub(super) fn placed_coordinates(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: Entity,
    layout: Rect,
    parent: ChildSpace,
) -> NodeCoordinates {
    let style = view.style(idx);
    let scroll_offset = view.scroll_offset(idx);
    // A popup's box is placed by the layer rather than by the flow it was
    // written in, so this is where the projection replaces it -- once, for
    // every pass that asks where a box is. Drawing, hit-testing and the rect a
    // caller reads back therefore agree by construction: none of them knows a
    // popup from any other box, and none can be told a different answer.
    let placed = view.popups.origin(idx);
    let parent = if placed.is_some() || view.is_open_popup(idx) {
        ChildSpace::root()
    } else {
        parent
    };
    let (origin, sticky) = if placed.is_some() {
        (parent.origin, [0.0, 0.0])
    } else if matches!(style.position, Position::Absolute | Position::Fixed) {
        (
            oof_containing_origin(view, layout_tree, inline_layout, idx, style.position, parent.origin),
            [0.0, 0.0],
        )
    } else if style.position == Position::Sticky {
        (
            parent.origin,
            sticky_offset(view, layout_tree, inline_layout, idx, layout, style),
        )
    } else {
        (parent.origin, [0.0, 0.0])
    };
    let border_box = acacia_core::engine::rect(
        placed.map_or(origin[0] + layout.x() + sticky[0], |origin| origin[0]),
        placed.map_or(origin[1] + layout.y() + sticky[1], |origin| origin[1]),
        layout.width(),
        layout.height(),
    );
    let transform = compose_local_transform(style, border_box, parent);
    NodeCoordinates {
        child_origin: [border_box.x() - scroll_offset[0], border_box.y() - scroll_offset[1]],
        border_box,
        transform,
        perspective: child_perspective(style, border_box),
    }
}

/// Resolve coordinates and transform for a `::before`/`::after` generated box,
/// accounting for out-of-flow containing-block hoisting when `position` is
/// `absolute` or `fixed`.
pub fn generated_box_coordinates(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    owner: Entity,
    box_: &crate::mounted::generated::GeneratedBox,
    owner_space: ChildSpace,
) -> NodeCoordinates {
    let style = &box_.computed_style;
    let mut layout = layout_tree.layout(box_.taffy_node);
    let origin = if matches!(style.position, Position::Absolute | Position::Fixed) {
        oof_containing_origin_for_taffy(
            view,
            layout_tree,
            inline_layout,
            box_.taffy_node,
            Some(owner),
            style.position,
            owner_space.origin,
        )
    } else {
        if let Some(parent) = layout_tree.parent(box_.taffy_node)
            && layout_tree.is_inline_context(parent)
        {
            let parent_layout = layout_tree.layout(parent);
            layout = acacia_core::engine::rect(
                layout.x() + parent_layout.x(),
                layout.y(),
                layout.width(),
                layout.height(),
            );
            layout = acacia_core::engine::rect(
                layout.x(),
                layout.y() + parent_layout.y(),
                layout.width(),
                layout.height(),
            );
        }
        owner_space.origin
    };
    let border_box = acacia_core::engine::rect(
        origin[0] + layout.x(),
        origin[1] + layout.y(),
        layout.width(),
        layout.height(),
    );
    let transform = compose_local_transform(style, border_box, owner_space);
    NodeCoordinates {
        child_origin: [border_box.x(), border_box.y()],
        border_box,
        transform,
        perspective: child_perspective(style, border_box),
    }
}

fn compose_local_transform(style: &ComputedStyle, border_box: Rect, parent: ChildSpace) -> Transform {
    let local = style.resolved_transform([border_box.width(), border_box.height()]);
    if local.is_identity() {
        parent.transform
    } else {
        let size = [border_box.width(), border_box.height()];
        let origin = style.transform_origin.resolve(size);
        let plane = local
            .about([border_box.x() + origin[0], border_box.y() + origin[1]])
            .then(parent.perspective);
        if style.backface_visibility == BackfaceVisibility::Hidden && plane.is_back_facing() {
            Transform::scaling(0.0, 0.0)
                .about([border_box.x() + size[0] / 2.0, border_box.y() + size[1] / 2.0])
                .then(parent.transform)
        } else {
            plane.flattened().then(parent.transform)
        }
    }
}

/// The eye `style`'s `perspective` puts in front of the children of a box at
/// `border_box`, looking at its `perspective-origin`.
fn child_perspective(style: &ComputedStyle, border_box: Rect) -> Transform {
    style.perspective.matrix().map_or(Transform::IDENTITY, |eye| {
        let origin = style
            .perspective_origin
            .resolve([border_box.width(), border_box.height()]);
        eye.about([border_box.x() + origin[0], border_box.y() + origin[1]])
    })
}

/// One node's border box in canvas space, through every ancestor's scroll
/// offset and every ancestor's transform.
///
/// A transformed box is not a rectangle, and this reports the smallest
/// rectangle holding it. That is what the axis-aligned readers of this answer
/// -- focus rings, scroll-into-view, accessibility bounds and the rect a
/// binding asks an element for -- can carry, and it is the same rectangle the
/// scissor clips a transformed subtree to.
pub fn absolute_layout_rect(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: Entity,
) -> Option<Rect> {
    let [x, y, width, height] = absolute_node_coordinates(view, layout_tree, inline_layout, idx)?.canvas_border_box();
    Some(acacia_core::engine::rect(x, y, width, height))
}

/// Visit every live node from the root down with the border box
/// [`absolute_layout_rect`] answers for it.
///
/// Each node is placed once, in the space its parent hands down, so a reader
/// of the whole document does not walk every node's ancestors.
pub fn for_each_layout_rect(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    mut visit: impl FnMut(Entity, Option<Rect>),
) {
    let mut pending = vec![(view.root(), Some(ChildSpace::root()))];
    while let Some((node, space)) = pending.pop() {
        let coordinates = space.and_then(|space| node_coordinates(view, layout_tree, inline_layout, node, space));
        visit(
            node,
            coordinates.map(|coordinates| {
                let [x, y, width, height] = coordinates.canvas_border_box();
                acacia_core::engine::rect(x, y, width, height)
            }),
        );
        let space = coordinates.map(ChildSpace::from);
        pending.extend(view.children(node).iter().map(|&child| (child, space)));
    }
}

pub fn absolute_node_coordinates(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: Entity,
) -> Option<NodeCoordinates> {
    if !view.is_live(idx) {
        return None;
    }
    let mut chain = Vec::new();
    let mut current = Some(idx);
    while let Some(node_idx) = current {
        chain.push(node_idx);
        current = view.parent(node_idx);
    }

    let mut space = ChildSpace::root();
    let mut result = None;
    for node_idx in chain.into_iter().rev() {
        let coordinates = node_coordinates(view, layout_tree, inline_layout, node_idx, space)?;
        space = coordinates.into();
        result = Some(coordinates);
    }
    result
}

pub(crate) fn positioning_parent(view: UITreeView<'_, '_>, layout_tree: &LayoutTree, node: Entity) -> Option<Entity> {
    if matches!(view.style(node).position, Position::Absolute | Position::Fixed) && view.popups.origin(node).is_none() {
        return view
            .taffy_node(node)
            .and_then(|id| layout_tree.containing_block(id))
            .map(|cb| layout_tree.node_data(cb).entity);
    }
    let mut parent = view.parent(node);
    while let Some(p) = parent {
        if view.style(p).display != Display::Contents {
            return Some(p);
        }
        parent = view.parent(p);
    }
    None
}

fn oof_containing_origin(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: Entity,
    position: Position,
    dom_parent_origin: [f32; 2],
) -> [f32; 2] {
    let Some(taffy_id) = view.taffy_node(idx) else {
        return [0.0, 0.0];
    };
    oof_containing_origin_for_taffy(
        view,
        layout_tree,
        inline_layout,
        taffy_id,
        view.parent(idx),
        position,
        dom_parent_origin,
    )
}

fn oof_containing_origin_for_taffy(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    taffy_id: taffy::NodeId,
    dom_parent: Option<Entity>,
    position: Position,
    dom_parent_origin: [f32; 2],
) -> [f32; 2] {
    let cb_dom = layout_tree
        .containing_block(taffy_id)
        .map(|cb| layout_tree.node_data(cb).entity);
    let Some(cb) = cb_dom else {
        return [0.0, 0.0];
    };
    if dom_parent == Some(cb) {
        return match position {
            Position::Fixed => {
                let scroll = view.scroll_offset(cb);
                [dom_parent_origin[0] + scroll[0], dom_parent_origin[1] + scroll[1]]
            }
            _ => dom_parent_origin,
        };
    }
    let Some(coords) = absolute_node_coordinates(view, layout_tree, inline_layout, cb) else {
        return [0.0, 0.0];
    };
    match position {
        Position::Fixed => [coords.border_box.x(), coords.border_box.y()],
        _ => coords.child_origin,
    }
}

fn sticky_offset(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: Entity,
    layout: Rect,
    style: &ComputedStyle,
) -> [f32; 2] {
    let has_inset = !matches!(style.inset.top, LengthPercentageAuto::Auto)
        || !matches!(style.inset.bottom, LengthPercentageAuto::Auto)
        || !matches!(style.inset.left, LengthPercentageAuto::Auto)
        || !matches!(style.inset.right, LengthPercentageAuto::Auto);
    if !has_inset {
        return [0.0, 0.0];
    }
    let mut cb = positioning_parent(view, layout_tree, idx);
    while let Some(node) = cb {
        if node == view.root() || view.style(node).display != Display::Inline {
            break;
        }
        cb = positioning_parent(view, layout_tree, node);
    }
    let Some(cb) = cb else {
        return [0.0, 0.0];
    };
    let mut chain = Vec::new();
    let mut cursor = Some(cb);
    let mut scroll_container = None;
    while let Some(node) = cursor {
        let ov = view.style(node).overflow();
        if is_scroll_container(ov.x) || is_scroll_container(ov.y) {
            scroll_container = Some(node);
            break;
        }
        if view.style(node).position == Position::Fixed {
            return [0.0, 0.0];
        }
        chain.push(node);
        cursor = positioning_parent(view, layout_tree, node);
    }
    let Some(scroller) = scroll_container else {
        return [0.0, 0.0];
    };
    let Some(scroller_layout) = view.layout_component(scroller) else {
        return [0.0, 0.0];
    };
    let Some(s_taffy) = scroller_layout.taffy_node else {
        return [0.0, 0.0];
    };
    let s_layout = layout_tree.layout(s_taffy);
    let [vw, vh] = if scroller == view.root() {
        layout_tree
            .viewport_size()
            .unwrap_or([s_layout.width(), s_layout.height()])
    } else {
        [s_layout.width(), s_layout.height()]
    };
    let (s_border, _, s_scrollbar) = layout_tree.final_edges(s_taffy);
    let [sx, sy] = scroller_layout.scroll_offset();
    let sp_left = sx + s_border.left;
    let sp_top = sy + s_border.top;
    let sp_right = sx + (vw - s_border.right - s_scrollbar.width).max(s_border.left);
    let sp_bottom = sy + (vh - s_border.bottom - s_scrollbar.height).max(s_border.top);

    let mut cb_ox = 0.0f32;
    let mut cb_oy = 0.0f32;
    for &anc in &chain {
        let Some(rect) = inline_layout
            .node_box(anc)
            .or_else(|| view.taffy_node(anc).map(|t| layout_tree.layout(t)))
        else {
            return [0.0, 0.0];
        };
        cb_ox += rect.x();
        cb_oy += rect.y();
    }
    let ox = cb_ox + layout.x();
    let oy = cb_oy + layout.y();

    let Some(cb_taffy) = view.taffy_node(cb) else {
        return [0.0, 0.0];
    };
    let (cb_border, cb_padding, _) = layout_tree.final_edges(cb_taffy);
    let (cb_left, cb_top, cb_right, cb_bottom) = if cb == scroller {
        let scroll_view = crate::systems::scroll::ScrollView {
            dom: view,
            layout_tree,
            inline_layout,
        };
        let extent = *scroller_layout
            .scroll_extent
            .get_or_init(|| crate::systems::scroll::content_extent_for(scroll_view, scroller, [vw, vh]));
        (
            cb_border.left + cb_padding.left,
            cb_border.top + cb_padding.top,
            (extent[0] - cb_border.right - cb_padding.right).max(ox + layout.width()),
            (extent[1] - cb_border.bottom - cb_padding.bottom).max(oy + layout.height()),
        )
    } else {
        let Some(cb_layout) = inline_layout
            .node_box(cb)
            .or_else(|| Some(layout_tree.layout(cb_taffy)))
        else {
            return [0.0, 0.0];
        };
        (
            cb_ox + cb_border.left + cb_padding.left,
            cb_oy + cb_border.top + cb_padding.top,
            (cb_ox + cb_layout.width() - cb_border.right - cb_padding.right)
                .max(cb_ox + cb_border.left + cb_padding.left),
            (cb_oy + cb_layout.height() - cb_border.bottom - cb_padding.bottom)
                .max(cb_oy + cb_border.top + cb_padding.top),
        )
    };

    let sp_w = (sp_right - sp_left).max(0.0);
    let sp_h = (sp_bottom - sp_top).max(0.0);
    let top = resolve_sticky_inset(style.inset.top, sp_h);
    let bottom = resolve_sticky_inset(style.inset.bottom, sp_h);
    let left = resolve_sticky_inset(style.inset.left, sp_w);
    let right = resolve_sticky_inset(style.inset.right, sp_w);
    let target_x = clamp_sticky_axis(ox, layout.width(), sp_left, sp_right, cb_left, cb_right, left, right);
    let target_y = clamp_sticky_axis(oy, layout.height(), sp_top, sp_bottom, cb_top, cb_bottom, top, bottom);
    [target_x - ox, target_y - oy]
}

fn is_scroll_container(overflow: Overflow) -> bool {
    matches!(overflow, Overflow::Hidden | Overflow::Scroll | Overflow::Auto)
}

fn resolve_sticky_inset(inset: LengthPercentageAuto, basis: f32) -> Option<f32> {
    match inset {
        LengthPercentageAuto::Px(v) => Some(v),
        LengthPercentageAuto::Percent(p) => Some(basis * p / 100.0),
        // A sticky box measures no `anchor()`: one is its fallback, or `auto`.
        LengthPercentageAuto::Calc(id) => id.evaluate_anchored(basis, &mut |_, _| None),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn clamp_sticky_axis(
    pos: f32,
    size: f32,
    sp_start: f32,
    sp_end: f32,
    cb_start: f32,
    cb_end: f32,
    inset_start: Option<f32>,
    inset_end: Option<f32>,
) -> f32 {
    let mut adjusted = pos;
    if let Some(end) = inset_end {
        let limit = (sp_end - end - size).max(cb_start.min(pos));
        if adjusted > limit {
            adjusted = limit;
        }
    }
    if let Some(start) = inset_start {
        let limit = (sp_start + start).min((cb_end - size).max(pos));
        if adjusted < limit {
            adjusted = limit;
        }
    }
    adjusted
}

/// A node's own text uses the same resolved content box that Taffy gives its
/// children, including percentage padding and border widths.
pub fn content_rect(layout_tree: &LayoutTree, node: taffy::NodeId, border: Rect) -> Rect {
    let (x, y) = layout_tree.content_origin(node);
    let (width, height) = layout_tree.content_box(node);
    acacia_core::engine::rect(border.x() + x, border.y() + y, width, height)
}

/// Where a node lays its own text: the content box of `border`, laid out as
/// taffy `node`.
///
/// A field of one line stands that line in the middle of the box, as a
/// browser's does, rather than at its top: how tall a field is drawn is the
/// author's choice, and its text should not hang from the padding to look
/// placed. The line keeps the fraction centring gives it, as every layout
/// position does; paint puts its baseline on a device pixel. A textarea's
/// lines run from the top, and anything that is not a field keeps its content
/// box.
pub fn field_text_rect(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    idx: Entity,
    node: taffy::NodeId,
    border: Rect,
) -> Rect {
    use crate::systems::controls::{field_variant, is_text_input, select};
    let content = content_rect(layout_tree, node, border);
    let single_line =
        (is_text_input(view, idx) && !field_variant::is_multiline(view, idx)) || select::is_select(view, idx);
    if !single_line {
        return content;
    }
    let style = view.style(idx);
    let line = view.line_height(style, style.font_size);
    acacia_core::engine::rect(
        content.x(),
        content.y() + (content.height() - line) * 0.5,
        content.width(),
        line,
    )
}

pub fn field_clip_rect(
    view: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    idx: Entity,
    node: taffy::NodeId,
    border: Rect,
) -> Option<Rect> {
    if !crate::systems::controls::is_text_input(view, idx) {
        return None;
    }
    let content = content_rect(layout_tree, node, border);
    let line = field_text_rect(view, layout_tree, idx, node, border);
    let top = content.y().min(line.y());
    let bottom = (content.y() + content.height()).max(line.y() + line.height());
    Some(acacia_core::engine::rect(
        content.x(),
        top,
        content.width(),
        bottom - top,
    ))
}
