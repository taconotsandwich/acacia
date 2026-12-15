//! A canvas mounted at an element of another canvas.
//!
//! Slint embeds a component at run time through a container element: the
//! embedded tree is laid out in the container's geometry and walked as part of
//! the container's subtree. A mount is that container in the retained model.
//! The host's layout decides where the element is, and this carries the box to
//! the mounted canvas as its viewport -- once per layout pass, after the host
//! was laid out, so the two never disagree within a frame.

use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_style::Transform;
use acacia_window::WindowId;

use crate::canvas::UICanvasMount;
use crate::mounted::{MountedUIInstance, UIDocumentStore};

use super::UIFrameContext;
use super::coordinates::{absolute_node_coordinates, content_rect};
use super::layout::{canvas_layout_size, canvas_size, canvas_window_placement};
use super::style::{CanvasMotionBatch, UIMediaPreferences, media_for_canvas, resolve_styles_with_motion};

/// What a mounted canvas knows of its mount.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasMount {
    pub target: UICanvasMount,
    /// Where the element was when its host was last laid out, or `None` while
    /// it is not placed.
    pub placement: Option<MountPlacement>,
    /// Where it was in the last paint of its window, or `None` while it was
    /// not drawn.
    pub layers: Option<MountLayers>,
    /// The element that held focus here when a modal scope up on a host took
    /// the window's keys from this canvas, which focus goes back to once
    /// nothing covers it.
    pub(crate) covered_focus: Option<acacia_ui_api::UIElementId>,
}

impl CanvasMount {
    pub fn new(target: UICanvasMount) -> Self {
        Self {
            target,
            placement: None,
            layers: None,
            covered_focus: None,
        }
    }
}

/// When a mounted canvas's document and its popups were drawn, counted in
/// layers from the start of the paint they were drawn in. A layer drawn later
/// is over every layer drawn before it, so of two mounted canvases a pointer
/// reaches, the one whose layer under it counts higher is on top there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountLayers {
    pub document: u32,
    pub popups: u32,
}

/// Where a mounted canvas sits: the content box of an element of its host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MountPlacement {
    /// The element's node in its host's document.
    pub node: u32,
    /// The size of the element's content box. The mounted canvas is drawn in
    /// its host's space, so this is in the host's layout pixels, and it is the
    /// size the mounted canvas is laid out at.
    pub size: [f32; 2],
    /// What maps the mounted canvas's space into its host's: to the corner of
    /// the content box, then through everything that moves the element.
    pub to_host: Transform,
    /// What maps it onto the host's window, in logical window pixels, or
    /// `None` when the host is not a rectangle on a window.
    pub(crate) to_window: Option<Transform>,
    /// The box its popups are kept inside, in its own space: the box of the
    /// canvas at the root of its chain of hosts, which is the one a window
    /// holds. A popup is the window's, not the element's.
    pub(crate) popup_viewport: [f32; 4],
}

/// The order canvases are laid out in: every host before the canvases mounted
/// in it, so each mounted canvas reads a box its host placed this frame.
///
/// A chain of mounts that loops never gets a placement, since no canvas in it
/// is placed first; its depth is only counted far enough to stop.
pub(super) fn layout_order(store: &UIDocumentStore) -> Vec<Entity> {
    let limit = store.iter().count();
    let host_of = |entity: Entity| {
        store
            .get(entity)
            .and_then(|state| state.mount)
            .map(|mount| mount.target.host)
    };
    let mut order: Vec<(usize, Entity)> = store
        .iter()
        .map(|(&entity, _)| {
            let mut depth = 0;
            let mut current = entity;
            while let Some(host) = host_of(current) {
                if depth == limit {
                    break;
                }
                depth += 1;
                current = host;
            }
            (depth, entity)
        })
        .collect();
    order.sort_unstable();
    order.into_iter().map(|(_, entity)| entity).collect()
}

/// Which canvases each window holds, in the order routing visits them.
///
/// `sort_order` ascending is the order a window draws its canvases in, and
/// canvases stating the same order are drawn in the order they were mounted.
/// Reversing both is the order the pointer meets them in: topmost first, so
/// the canvas drawn over another answers for the window before it does. A
/// canvas mounted at an element is drawn inside its host, over the element,
/// so it is met just ahead of the host it is drawn in.
pub fn routing_order(world: &World) -> Vec<(WindowId, Vec<acacia_core::Entity>)> {
    world
        .get_resource::<UIDocumentStore>()
        .map_or_else(Vec::new, |store| store_routing_order(&store))
}

/// [`routing_order`] of the canvases in `store`.
pub(crate) fn store_routing_order(store: &UIDocumentStore) -> Vec<(WindowId, Vec<acacia_core::Entity>)> {
    let mut windows: BTreeMap<WindowId, Vec<(u8, i16, acacia_core::Entity)>> = BTreeMap::new();
    // The placed canvases mounted in each host.
    let mut mounted: BTreeMap<acacia_core::Entity, Vec<acacia_core::Entity>> = BTreeMap::new();
    for (&entity, state) in store.iter() {
        // A mounted canvas holds no part of a window of its own: it is met
        // where its host is, and one with no place is met nowhere.
        match state.mount {
            Some(mount) if mount.placement.is_some() => {
                mounted.entry(mount.target.host).or_default().push(entity);
            }
            Some(_) => {}
            None => windows
                .entry(state.target_window)
                .or_default()
                .push((state.sort_layer, state.sort_order, entity)),
        }
    }
    windows
        .into_iter()
        .map(|(window, mut canvases)| {
            canvases.sort_by(|left, right| right.cmp(left));
            let mut order = Vec::new();
            for (_, _, entity) in canvases {
                push_with_mounted(&mounted, entity, &mut order);
            }
            (window, order)
        })
        .collect()
}

/// Push `canvas` onto `order` just behind the canvases mounted in it, which
/// are drawn over it at its elements.
///
/// Only a canvas a window holds starts a descent, and each canvas has one
/// host, so a chain of mounts that loops is never reached.
fn push_with_mounted(
    mounted: &BTreeMap<acacia_core::Entity, Vec<acacia_core::Entity>>,
    canvas: acacia_core::Entity,
    order: &mut Vec<acacia_core::Entity>,
) {
    for &inner in mounted.get(&canvas).into_iter().flatten().rev() {
        push_with_mounted(mounted, inner, order);
    }
    order.push(canvas);
}

/// Place the mounted canvas `entity` at its element, where its host was just
/// laid out. A canvas that is not mounted is left as it is.
///
/// The canvas's styles were resolved before its host was laid out, against
/// the box the element had the frame before. When the box is now another
/// size, the values that read it are resolved again here, before the canvas
/// is laid out at it.
pub fn place(
    store: &mut UIDocumentStore,
    entity: Entity,
    frame_context: &UIFrameContext,
    preferences: UIMediaPreferences,
    _time_secs: f64,
) {
    place_with_motion(store, entity, frame_context, preferences, None);
}

pub(crate) fn place_with_motion(
    store: &mut UIDocumentStore,
    entity: Entity,
    frame_context: &UIFrameContext,
    preferences: UIMediaPreferences,
    motion: Option<&mut CanvasMotionBatch>,
) {
    let Some(target) = store
        .get(entity)
        .and_then(|state| state.mount)
        .map(|mount| mount.target)
    else {
        return;
    };
    let placement = store
        .get(target.host)
        .and_then(|host| element_placement(host, target, frame_context));
    let Some(state) = store.get_mut(entity) else {
        return;
    };
    let Some(mount) = state.mount.as_mut() else {
        return;
    };
    mount.placement = placement;
    let media = media_for_canvas(state, frame_context, preferences);
    if state.last_style_environment != Some(media) {
        resolve_styles_with_motion(state, media, motion);
    }
}

/// Where `target`'s element is in `host`, or `None` while it is not placed: a
/// host that is not laid out in anything itself, a handle the host does not
/// recognise, or an element that is not shown.
fn element_placement(
    host: &MountedUIInstance,
    target: UICanvasMount,
    frame_context: &UIFrameContext,
) -> Option<MountPlacement> {
    canvas_size(host, frame_context)?;
    host.last_layout_size?;
    let node = host.resolve(target.element).ok()?;
    let view = host.view();
    if !view.is_displayed(node) {
        return None;
    }
    let taffy_node = view.live_node(node)?.state().taffy_node?;
    let coordinates = absolute_node_coordinates(view, &host.layout_tree, &host.inline_layout, node)?;
    let content = content_rect(&host.layout_tree, taffy_node, coordinates.border_box);
    let to_host = Transform::translation(content.x, content.y).then(coordinates.transform);
    let size = [content.width.max(0.0), content.height.max(0.0)];
    let popup_viewport = to_host.inverse().map_or([0.0, 0.0, size[0], size[1]], |from_host| {
        from_host.map_rect(host.popup_viewport())
    });
    Some(MountPlacement {
        node,
        size,
        to_host,
        to_window: canvas_to_window(host, frame_context).map(|onto| to_host.then(onto)),
        popup_viewport,
    })
}

/// What maps `canvas`'s own space onto its window, in logical window pixels,
/// or `None` while it is not a rectangle on one.
fn canvas_to_window(canvas: &MountedUIInstance, frame_context: &UIFrameContext) -> Option<Transform> {
    if let Some(mount) = &canvas.mount {
        return mount.placement?.to_window;
    }
    let (placement, (viewport_width, viewport_height)) = canvas_window_placement(
        canvas,
        &frame_context.window_sizes,
        frame_context.authoring_preview.as_ref(),
        &frame_context.camera_viewports,
    )?;
    let (layout_width, layout_height) = canvas_layout_size(canvas, viewport_width, viewport_height);
    if layout_width <= 0.0 || layout_height <= 0.0 {
        return None;
    }
    Some(
        Transform::scaling(placement[2] / layout_width, placement[3] / layout_height)
            .then(Transform::translation(placement[0], placement[1])),
    )
}
