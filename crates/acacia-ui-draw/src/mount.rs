//! Paint of a canvas mounted at an element of another canvas.
//!
//! A mounted canvas is drawn as part of its host: where the host's walk
//! reaches the element, after what the element holds and before its `::after`
//! box, the mounted document is walked into the host's own batches. So it is
//! inside every clip the host has open there and under everything the host
//! draws after the element.
//!
//! Its popups are the window's, the way a popup a component opens is in Slint
//! wherever the component is embedded: they are drawn over everything the
//! canvas the window holds draws, its own popups included, from a clean clip
//! and through the map the mounted document was drawn through. The canvases
//! mounted in one window canvas give theirs in the order their documents were
//! drawn, so one drawn over another has its popups over the other's too.
//!
//! Each mounted document and each mounted canvas's popups is a layer over the
//! ones drawn before it, and the canvas keeps where its two were. That is the
//! order a pointer is taken in where it reaches several mounted canvases.

use acacia_core::Entity;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_paint::ClipShape;
use acacia_ui_style::Transform;

use acacia_ui_mount::mounted::{MountedDom, MountedUiInstance, UiDocumentStore};
use acacia_ui_mount::systems::coordinates::{ChildSpace, NodeCoordinates, content_rect};
use acacia_ui_mount::systems::mount::MountLayers;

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
    /// The mounted canvases the window canvas being walked has drawn, in the
    /// order it drew them, each with what maps it into that canvas. Their
    /// popups are drawn once the window canvas has drawn its own.
    drawn: Vec<(usize, Transform)>,
    /// How many layers of mounted canvases this paint has drawn so far.
    layers: u32,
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
        // Every mounted canvas is undrawn until this paint draws it.
        for (_, state) in store.iter_mut() {
            if let Some(mount) = state.mount.as_mut() {
                mount.layers = None;
            }
        }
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
            drawn: Vec::new(),
            layers: 0,
        }
    }

    /// Count the layer about to be drawn, and answer its place.
    fn layer(&mut self) -> u32 {
        let layer = self.layers;
        self.layers += 1;
        layer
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

/// Which part of a canvas one walk draws.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// The document, with every canvas mounted in it.
    Document,
    /// The open popups, over each other in the order they opened.
    Popups,
}

/// Draw a canvas a window holds into `builder`: its document, then its open
/// popups over it, then the open popups of the canvases mounted in it.
pub(super) fn paint_canvas(
    entity: Entity,
    state: &mut MountedUiInstance,
    mounts: &mut Mounts,
    builder: &mut DrawListBuilder,
) {
    paint_part(entity, state, Part::Document, mounts, builder);
    paint_part(entity, state, Part::Popups, mounts, builder);
    // A popup of a mounted canvas can hold an element another canvas is
    // mounted at, whose popups then join the end of the list.
    let mut next = 0;
    while let Some(&(index, base)) = mounts.drawn.get(next) {
        next += 1;
        let Some(mut mounted) = mounts.pending[index].state.take() else {
            continue;
        };
        let layer = mounts.layer();
        if let Some(layers) = mounted
            .mount
            .as_mut()
            .and_then(|mount| mount.layers.as_mut())
        {
            layers.popups = layer;
        }
        let scope = builder.enter_mount(base);
        let entity = mounts.pending[index].entity;
        paint_part(entity, &mut mounted, Part::Popups, mounts, builder);
        builder.leave_mount(scope);
        for node in &mut mounted.nodes {
            node.dirty.remove(DirtyFlags::PAINT_DIRTY);
        }
        mounts.pending[index].state = Some(mounted);
    }
    mounts.drawn.clear();
}

/// Draw one part of `state` into `builder`.
///
/// Each popup is drawn from a clean clip and a canvas-space origin: the layer
/// decided where the box is, and a popup is not confined by the boxes it was
/// written among.
fn paint_part(
    entity: Entity,
    state: &mut MountedUiInstance,
    part: Part,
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
    let roots: Vec<u32> = match part {
        Part::Document => vec![state.root()],
        Part::Popups => state
            .popups
            .iter()
            .map(|popup| popup.node)
            .filter(|&node| view.is_displayed(node))
            .collect(),
    };
    for node in roots {
        if part == Part::Popups {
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

/// Draw the document of every canvas mounted at `node` of the canvas being
/// walked, in the content box of the element laid out at `coordinates`.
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
        if let Some(base) = builder.base() {
            mounts.drawn.push((index, base));
        }
        let layer = mounts.layer();
        if let Some(mount) = state.mount.as_mut() {
            mount.layers = Some(MountLayers {
                document: layer,
                popups: layer,
            });
        }
        paint_part(entity, &mut state, Part::Document, mounts, builder);
        builder.leave_mount(scope);
        builder.pop_clip();
        mounts.pending[index].state = Some(state);
    }
}

/// `shape`, stated in a mounted canvas, in the canvas `base` maps it into.
///
/// A translation or a scale maps every shape onto one of its own kind. Any
/// other map keeps only a polygon exact; a rectangle or an ellipse becomes
/// the rectangle bounding it, which is what a scissor of a transformed box
/// cuts as well. A tilted or projected map is never a scale.
pub(super) fn map_clip(shape: ClipShape, base: Transform) -> ClipShape {
    let scale = base
        .affine()
        .filter(|&[a, b, c, d, _, _]| b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0)
        .map(|[a, _, _, d, _, _]| [a, d]);
    match (shape, scale) {
        (ClipShape::Everything, _) => ClipShape::Everything,
        (ClipShape::Polygon { points, even_odd }, _) => ClipShape::Polygon {
            points: points.into_iter().map(|point| base.apply(point)).collect(),
            even_odd,
        },
        (ClipShape::Rect(rect), _) => ClipShape::Rect(base.map_rect(rect)),
        (ClipShape::RoundedRect { rect, radii }, Some([a, d])) => ClipShape::RoundedRect {
            rect: base.map_rect(rect),
            radii: radii.map(|[x, y]| [x * a, y * d]),
        },
        (ClipShape::Ellipse { center, radii }, Some([a, d])) => ClipShape::Ellipse {
            center: base.apply(center),
            radii: [radii[0] * a, radii[1] * d],
        },
        (ClipShape::RoundedRect { rect, .. }, None) => ClipShape::Rect(base.map_rect(rect)),
        (ClipShape::Ellipse { center, radii }, None) => ClipShape::Rect(base.map_rect([
            center[0] - radii[0],
            center[1] - radii[1],
            radii[0] * 2.0,
            radii[1] * 2.0,
        ])),
    }
}
