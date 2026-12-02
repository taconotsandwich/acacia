use acacia_core::Rect;
use acacia_ui_layout::LayoutTree;
use acacia_ui_style::{BackfaceVisibility, ComputedStyle, Transform};

use crate::canvas_state::InlineLayoutState;
use crate::mounted::MountedDom;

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
            self.border_box.x,
            self.border_box.y,
            self.border_box.width,
            self.border_box.height,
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
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: u32,
    parent: ChildSpace,
) -> Option<NodeCoordinates> {
    let node = &view.nodes[idx as usize];
    if node.computed_style.display == acacia_ui_style::Display::Contents {
        return Some(NodeCoordinates {
            border_box: Rect {
                x: parent.origin[0],
                y: parent.origin[1],
                width: 0.0,
                height: 0.0,
            },
            child_origin: parent.origin,
            transform: parent.transform,
            perspective: parent.perspective,
        });
    }
    let layout = inline_layout
        .node_box(idx)
        .or_else(|| node.taffy_node.map(|node| layout_tree.layout(node)))?;
    Some(placed_coordinates(view, idx, layout, parent))
}

pub(super) fn placed_coordinates(view: MountedDom<'_>, idx: u32, layout: Rect, parent: ChildSpace) -> NodeCoordinates {
    let node = &view.nodes[idx as usize];
    // A popup's box is placed by the layer rather than by the flow it was
    // written in, so this is where the projection replaces it -- once, for
    // every pass that asks where a box is. Drawing, hit-testing and the rect a
    // caller reads back therefore agree by construction: none of them knows a
    // popup from any other box, and none can be told a different answer.
    // A popup's arrow is projected along its edge to point at the anchor.
    let placed = view.popups.origin(idx);
    let nudge = view.popups.nudge(idx).unwrap_or([0.0, 0.0]);
    let parent = if placed.is_some() { ChildSpace::root() } else { parent };
    let border_box = Rect {
        x: placed.map_or(parent.origin[0] + layout.x + nudge[0], |origin| origin[0]),
        y: placed.map_or(parent.origin[1] + layout.y + nudge[1], |origin| origin[1]),
        width: layout.width,
        height: layout.height,
    };
    // The matrix is worked out here rather than stored on the node because it
    // needs the box: `transform: translate(50%)` and the point the box turns
    // about are both fractions of a border box that has to have been measured
    // first. Resolving it where the box is already in hand is also what keeps
    // it from ever going stale -- a restyle that only repaints never has to
    // remember to resolve anything.
    let style = view.style(idx);
    let local = style.resolved_transform([border_box.width, border_box.height]);
    // A box turns about a point of its own, stated as a fraction of the box it
    // has just been measured into. Conjugating by that point is what lets the
    // subtree below keep accumulating untransformed positions: the whole
    // chain stays one matrix instead of one coordinate space per transform.
    let transform = if local.is_identity() {
        parent.transform
    } else {
        let size = [border_box.width, border_box.height];
        let origin = style.transform_origin.resolve(size);
        let plane = local
            .about([border_box.x + origin[0], border_box.y + origin[1]])
            .then(parent.perspective);
        if style.backface_visibility == BackfaceVisibility::Hidden && plane.is_back_facing() {
            // A box showing its back covers nothing, and neither does
            // anything drawn into it: collapsed onto its centre, it is drawn
            // nowhere, bounds nothing and has no inverse to point through.
            Transform::scaling(0.0, 0.0)
                .about([border_box.x + size[0] / 2.0, border_box.y + size[1] / 2.0])
                .then(parent.transform)
        } else {
            plane.flattened().then(parent.transform)
        }
    };
    NodeCoordinates {
        child_origin: [
            border_box.x - node.scroll_offset[0],
            border_box.y - node.scroll_offset[1],
        ],
        border_box,
        transform,
        perspective: child_perspective(style, border_box),
    }
}

/// The eye `style`'s `perspective` puts in front of the children of a box at
/// `border_box`, looking at its `perspective-origin`.
fn child_perspective(style: &ComputedStyle, border_box: Rect) -> Transform {
    style.perspective.matrix().map_or(Transform::IDENTITY, |eye| {
        let origin = style.perspective_origin.resolve([border_box.width, border_box.height]);
        eye.about([border_box.x + origin[0], border_box.y + origin[1]])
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
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: u32,
) -> Option<Rect> {
    let [x, y, width, height] = absolute_node_coordinates(view, layout_tree, inline_layout, idx)?.canvas_border_box();
    Some(Rect { x, y, width, height })
}

pub fn absolute_node_coordinates(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: u32,
) -> Option<NodeCoordinates> {
    if idx as usize >= view.len() {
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

/// A node's own text uses the same resolved content box that Taffy gives its
/// children, including percentage padding and border widths.
pub fn content_rect(layout_tree: &LayoutTree, node: taffy::NodeId, border: Rect) -> Rect {
    let (x, y) = layout_tree.content_origin(node);
    let (width, height) = layout_tree.content_box(node);
    Rect {
        x: border.x + x,
        y: border.y + y,
        width,
        height,
    }
}

/// Where a node lays its own text: the content box of `border`, laid out as
/// taffy `node`.
///
/// A field of one line stands that line in the middle of the box, as a
/// browser's does, rather than at its top: how tall a field is drawn is the
/// author's choice, and its text should not hang from the padding to look
/// placed. The line lands on a whole pixel so its glyphs stay crisp whatever
/// the box's height. A textarea's lines run from the top, and anything that is
/// not a field keeps its content box.
pub fn field_text_rect(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    idx: u32,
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
    let line = style.line_height.resolve(style.font_size);
    Rect {
        y: (content.y + (content.height - line) * 0.5).round(),
        height: line,
        ..content
    }
}
