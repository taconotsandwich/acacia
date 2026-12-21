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

use acacia_core::{Color, Entity, Rect};
use acacia_ui_layout::LayoutTree;
use acacia_ui_paint::ClipShape;
use acacia_ui_style::{ComputedStyle, Display, PseudoElement, Transform, Visibility};

use acacia_ui_mount::ecs_dom::{UITreeView, UIWorldViews};
use acacia_ui_mount::mounted::{MountedUIInstance, UIDocumentStore};
use acacia_ui_mount::systems::coordinates::{ChildSpace, NodeCoordinates, content_rect};
use acacia_ui_mount::systems::mount::MountLayers;

use super::builder::DrawListBuilder;
use super::cache::paint_backdrop_in_rect;
use super::geometry::{
    ReplacedImage, TextPositioning, emit_node_geometry_with_opacity, replay_box_surfaces_with_style,
};
use super::paint_node_cached;

/// The placed mounted canvases, borrowed from the store beside the canvases
/// the windows hold, so a host's walk can draw one of them while it holds its
/// own document.
///
/// A canvas stays in the store while it is drawn. What the store keeps for a
/// canvas beside its document, such as the handles of the listeners
/// registered on it and its accessibility ids, lasts as long as the canvas is
/// in the store, and a paint leaves all of it as it was.
pub(super) struct Mounts<'s> {
    pending: Vec<Pending<'s>>,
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

struct Pending<'s> {
    host: Entity,
    node: Entity,
    entity: Entity,
    /// `None` only while it is being drawn.
    state: Option<&'s mut MountedUIInstance>,
}

/// The canvases a window holds, in store order, each to be drawn as an entry
/// of its own.
pub(super) type WindowCanvases<'s> = Vec<(Entity, &'s mut MountedUIInstance)>;

impl<'s> Mounts<'s> {
    /// Split the canvases of `store` into the ones a window holds and the
    /// mounted canvases that have a place, which their hosts draw. A mounted
    /// canvas that has none is in neither, and is drawn nowhere.
    pub(super) fn split(store: &'s mut UIDocumentStore) -> (Self, WindowCanvases<'s>) {
        let mut windows = Vec::new();
        let mut pending = Vec::new();
        for (&entity, state) in store.iter_mut() {
            let Some(mount) = state.mount.as_mut() else {
                windows.push((entity, state));
                continue;
            };
            // Every mounted canvas is undrawn until this paint draws it.
            mount.layers = None;
            let host = mount.target.host();
            let Some(placement) = mount.placement else {
                continue;
            };
            pending.push(Pending {
                host,
                node: placement.node,
                entity,
                state: Some(state),
            });
        }
        let mounts = Self {
            pending,
            canvas: None,
            drawn: Vec::new(),
            layers: 0,
        };
        (mounts, windows)
    }

    /// Count the layer about to be drawn, and answer its place.
    fn layer(&mut self) -> u32 {
        let layer = self.layers;
        self.layers += 1;
        layer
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
    views: &UIWorldViews<'_>,
    entity: Entity,
    state: &mut MountedUIInstance,
    mounts: &mut Mounts<'_>,
    builder: &mut DrawListBuilder,
    painted_roots: &mut Vec<Entity>,
) {
    paint_part(views, entity, state, Part::Document, mounts, builder);
    paint_part(views, entity, state, Part::Popups, mounts, builder);
    // A popup of a mounted canvas can hold an element another canvas is
    // mounted at, whose popups then join the end of the list.
    let mut next = 0;
    while let Some(&(index, base)) = mounts.drawn.get(next) {
        next += 1;
        let Some(mounted) = mounts.pending[index].state.take() else {
            continue;
        };
        let layer = mounts.layer();
        if let Some(layers) = mounted.mount.as_mut().and_then(|mount| mount.layers.as_mut()) {
            layers.popups = layer;
        }
        let scope = builder.enter_mount(base);
        let entity = mounts.pending[index].entity;
        paint_part(views, entity, mounted, Part::Popups, mounts, builder);
        builder.leave_mount(scope);
        painted_roots.push(mounted.root());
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
    views: &UIWorldViews<'_>,
    entity: Entity,
    state: &mut MountedUIInstance,
    part: Part,
    mounts: &mut Mounts<'_>,
    builder: &mut DrawListBuilder,
) {
    let outer = mounts.canvas.replace(entity);
    let focused_node = state.focused_node;
    let caret_shown = focused_node.is_none_or(|node| state.caret_blink.shown(node));
    let root = state.root();
    let viewport = state.popup_viewport();
    let (view, layout_tree, inline_layout, generated, geometry_cache) = state.paint_parts(views);
    // What the focused field is doing is what a caret, a highlight and a
    // preedit are drawn from; no other field has any of the three on screen.
    let focused_field = focused_node.and_then(|node| view.field(node));
    let roots: Vec<Entity> = match part {
        Part::Document => vec![root],
        Part::Popups => view
            .popups
            .iter()
            .map(|popup| popup.node)
            .filter(|&node| view.is_displayed(node))
            .collect(),
    };
    for node in roots {
        if part == Part::Popups {
            builder.clip_to_root();
            if acacia_ui_mount::popup::authored::has_modal_backdrop(view, node) {
                paint_dialog_backdrop(view, node, viewport, builder);
            }
        }
        paint_node_cached(
            views,
            view,
            layout_tree,
            inline_layout,
            geometry_cache,
            focused_node,
            focused_field,
            caret_shown,
            generated,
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
    views: &UIWorldViews<'_>,
    mounts: &mut Mounts<'_>,
    node: Entity,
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
        let Some(state) = pending.state.take() else {
            continue;
        };
        let entity = pending.entity;
        let content = content_rect(layout_tree, taffy_node, coordinates.border_box);
        // The box is stated in the element's own space and the clip in the
        // canvas, the way the element's own overflow clip is.
        builder.push_clip(
            coordinates
                .transform
                .map_rect([content.x, content.y, content.width, content.height]),
        );
        let scope = builder.enter_mount(Transform::translation(content.x, content.y).then(coordinates.transform));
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
        paint_part(views, entity, state, Part::Document, mounts, builder);
        builder.leave_mount(scope);
        builder.pop_clip();
        mounts.pending[index].state = Some(state);
    }
}

/// Draw the `::backdrop` pseudo-element of a modal `<dialog>` over `viewport`,
/// immediately behind the dialog itself.
fn paint_dialog_backdrop(view: UITreeView<'_, '_>, dialog: Entity, viewport: [f32; 4], builder: &mut DrawListBuilder) {
    let rect = Rect {
        x: viewport[0],
        y: viewport[1],
        width: viewport[2],
        height: viewport[3],
    };
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let default_style;
    let style = match view.part_style(dialog, PseudoElement::Backdrop) {
        Some(authored) => {
            if authored.display == Display::None
                || authored.visibility != Visibility::Visible
                || authored.opacity <= 0.0
            {
                return;
            }
            authored
        }
        None => {
            default_style = ComputedStyle {
                background_color: Color::new(0.0, 0.0, 0.0, 0.1),
                ..ComputedStyle::default()
            };
            &default_style
        }
    };
    paint_backdrop_in_rect(style, rect, Transform::IDENTITY, style.opacity, builder);
    let geo = emit_node_geometry_with_opacity(
        style,
        &rect,
        rect.width,
        None,
        style.opacity,
        TextPositioning::Flow,
        None,
        ReplacedImage::None,
        None,
    );
    builder.set_transform(None);
    builder.grow_layers(viewport);
    replay_box_surfaces_with_style(&geo, Some((style, &rect, Transform::IDENTITY)), builder, 1.0);
}

/// `shape`, stated in a mounted canvas, in the canvas `base` maps it into.
pub(super) fn map_clip(shape: ClipShape, base: Transform) -> ClipShape {
    shape.transformed(base.matrix())
}
