//! Paint of a canvas mounted at an element of another canvas.
//!
//! A mounted canvas is drawn as part of its host: where the host's walk
//! reaches the element, after what the element holds and before its `::after`
//! box, the mounted document is walked into the host's own batches. So it is
//! inside every clip the host has open there, under everything the host draws
//! after the element, and under the host's popups, which are drawn last.

use acacia_core::Entity;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_paint::ClipShape;
use acacia_ui_style::Transform;

use crate::mounted::{MountedDom, MountedUiInstance, UiDocumentStore};
use crate::systems::coordinates::{content_rect, ChildSpace, NodeCoordinates};

use super::builder::DrawListBuilder;
use super::paint_node_cached;

/// The placed mounted canvases, out of the store while the canvases they are
/// mounted in are drawn, so a host's walk can draw one of them while it holds
/// its own document.
pub(super) struct Mounts {
    pending: Vec<Pending>,
    /// The canvas being walked, whose elements the canvases mounted in it
    /// are looked up under.
    canvas: Option<Entity>,
}

struct Pending {
    host: Entity,
    node: u32,
    entity: Entity,
    /// `None` only while it is being drawn.
    state: Option<MountedUiInstance>,
}

impl Mounts {
    /// Take every mounted canvas that has a place out of `store`. One that has
    /// none stays, and is drawn nowhere.
    pub(super) fn take(store: &mut UiDocumentStore) -> Self {
        let placed: Vec<(Entity, Entity, u32)> = store
            .iter()
            .filter_map(|(&entity, state)| {
                let mount = state.mount?;
                Some((entity, mount.target.host, mount.placement?.node))
            })
            .collect();
        let pending = placed
            .into_iter()
            .filter_map(|(entity, host, node)| {
                Some(Pending {
                    host,
                    node,
                    entity,
                    state: Some(store.remove(entity)?),
                })
            })
            .collect();
        Self {
            pending,
            canvas: None,
        }
    }

    /// Put every mounted canvas back where [`Self::take`] found it.
    pub(super) fn restore(self, store: &mut UiDocumentStore) {
        for pending in self.pending {
            if let Some(state) = pending.state {
                store.insert(pending.entity, state);
            }
        }
    }
}

/// Draw `state`'s document, then its open popups over it, into `builder`.
pub(super) fn paint_document(
    entity: Entity,
    state: &mut MountedUiInstance,
    mounts: &mut Mounts,
    builder: &mut DrawListBuilder,
) {
    let outer = mounts.canvas.replace(entity);
    let focused_node = state.focused_node;
    // What the focused field is doing is what a caret, a highlight and a
    // preedit are drawn from; no other field has any of the three on screen.
    let focused_field = focused_node.and_then(|node| state.text_fields.get(&node));
    let caret_shown = focused_node.is_none_or(|node| state.caret_blink.shown(node));
    let view = MountedDom {
        dom: &state.dom,
        nodes: &state.nodes,
        visual_order: &state.visual_order,
        popups: &state.popups,
        text_fields: &state.text_fields,
    };
    // The document, and then the open popups over it and over each other in
    // the order they opened. Each popup is drawn from a clean clip and a
    // canvas-space origin: the layer decided where the box is, and a popup is
    // not confined by the boxes it was written among.
    let popups = state
        .popups
        .iter()
        .map(|popup| popup.node)
        .filter(|&node| view.is_displayed(node));
    for (index, node) in std::iter::once(state.root()).chain(popups).enumerate() {
        if index > 0 {
            builder.clip_to_root();
        }
        paint_node_cached(
            view,
            &state.layout_tree,
            &state.inline_layout,
            &state.shaped_text,
            &state.shaped_text_keys,
            &mut state.geometry_cache,
            &state.compositor_opacity,
            focused_node,
            focused_field,
            caret_shown,
            &state.generated,
            node,
            ChildSpace::root(),
            mounts,
            builder,
        );
    }
    mounts.canvas = outer;
}

/// Draw every canvas mounted at `node` of the canvas being walked, in the
/// content box of the element laid out at `coordinates`.
pub(super) fn paint_at(
    mounts: &mut Mounts,
    node: u32,
    layout_tree: &LayoutTree,
    taffy_node: Option<taffy::NodeId>,
    coordinates: NodeCoordinates,
    builder: &mut DrawListBuilder,
) {
    let (Some(host), Some(taffy_node)) = (mounts.canvas, taffy_node) else {
        return;
    };
    for index in 0..mounts.pending.len() {
        let pending = &mut mounts.pending[index];
        if pending.host != host || pending.node != node {
            continue;
        }
        let Some(mut state) = pending.state.take() else {
            continue;
        };
        let entity = pending.entity;
        let content = content_rect(layout_tree, taffy_node, coordinates.border_box);
        // The box is stated in the element's own space and the clip in the
        // canvas, the way the element's own overflow clip is.
        builder.push_clip(coordinates.transform.map_rect([
            content.x,
            content.y,
            content.width,
            content.height,
        ]));
        let scope = builder
            .enter_mount(Transform::translation(content.x, content.y).then(coordinates.transform));
        paint_document(entity, &mut state, mounts, builder);
        builder.leave_mount(scope);
        builder.pop_clip();
        for node in &mut state.nodes {
            node.dirty.remove(DirtyFlags::PAINT_DIRTY);
        }
        mounts.pending[index].state = Some(state);
    }
}

/// `shape`, stated in a mounted canvas, in the canvas `base` maps it into.
///
/// A translation or a scale maps every shape onto one of its own kind. Any
/// other map keeps only a polygon exact; a rectangle or an ellipse becomes
/// the rectangle bounding it, which is what a scissor of a transformed box
/// cuts as well.
pub(super) fn map_clip(shape: ClipShape, base: Transform) -> ClipShape {
    let [a, b, c, d, _, _] = base.matrix();
    let axis_aligned = b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0;
    match shape {
        ClipShape::Everything => ClipShape::Everything,
        ClipShape::Polygon { points, even_odd } => ClipShape::Polygon {
            points: points.into_iter().map(|point| base.apply(point)).collect(),
            even_odd,
        },
        ClipShape::Rect(rect) => ClipShape::Rect(base.map_rect(rect)),
        ClipShape::RoundedRect { rect, radii } if axis_aligned => ClipShape::RoundedRect {
            rect: base.map_rect(rect),
            radii: radii.map(|[x, y]| [x * a, y * d]),
        },
        ClipShape::Ellipse { center, radii } if axis_aligned => ClipShape::Ellipse {
            center: base.apply(center),
            radii: [radii[0] * a, radii[1] * d],
        },
        ClipShape::RoundedRect { rect, .. } => ClipShape::Rect(base.map_rect(rect)),
        ClipShape::Ellipse { center, radii } => ClipShape::Rect(base.map_rect([
            center[0] - radii[0],
            center[1] - radii[1],
            radii[0] * 2.0,
            radii[1] * 2.0,
        ])),
    }
}
