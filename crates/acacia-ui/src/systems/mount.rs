//! A canvas mounted at an element of another canvas.
//!
//! Slint embeds a component at run time through a container element: the
//! embedded tree is laid out in the container's geometry and walked as part of
//! the container's subtree. A mount is that container in the retained model.
//! The host's layout decides where the element is, and this carries the box to
//! the mounted canvas as its viewport -- once per layout pass, after the host
//! was laid out, so the two never disagree within a frame.

use acacia_core::Entity;
use acacia_ui_style::Transform;

use crate::canvas::UICanvasMount;
use crate::mounted::{MountedUiInstance, UiDocumentStore};

use super::UiFrameContext;
use super::coordinates::{absolute_node_coordinates, content_rect};
use super::layout::{canvas_layout_size, canvas_size, canvas_window_placement};
use super::style::{UiMediaPreferences, media_for_canvas, resolve_styles_for_canvas};

/// What a mounted canvas knows of its mount.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CanvasMount {
    pub(crate) target: UICanvasMount,
    /// Where the element was when its host was last laid out, or `None` while
    /// it is not placed.
    pub(crate) placement: Option<MountPlacement>,
    /// Where it was in the last paint of its window, or `None` while it was
    /// not drawn.
    pub(crate) layers: Option<MountLayers>,
    /// The element that held focus here when a modal scope up on a host took
    /// the window's keys from this canvas, which focus goes back to once
    /// nothing covers it.
    pub(crate) covered_focus: Option<acacia_ui_api::UiElementId>,
}

impl CanvasMount {
    pub(crate) fn new(target: UICanvasMount) -> Self {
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
pub(crate) struct MountLayers {
    pub(crate) document: u32,
    pub(crate) popups: u32,
}

/// Where a mounted canvas sits: the content box of an element of its host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MountPlacement {
    /// The element's node in its host's document.
    pub(crate) node: u32,
    /// The size of the element's content box. The mounted canvas is drawn in
    /// its host's space, so this is in the host's layout pixels, and it is the
    /// size the mounted canvas is laid out at.
    pub(crate) size: [f32; 2],
    /// What maps the mounted canvas's space into its host's: to the corner of
    /// the content box, then through everything that moves the element.
    pub(crate) to_host: Transform,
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
pub(super) fn layout_order(store: &UiDocumentStore) -> Vec<Entity> {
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

/// Place the mounted canvas `entity` at its element, where its host was just
/// laid out. A canvas that is not mounted is left as it is.
///
/// The canvas's styles were resolved before its host was laid out, against
/// the box the element had the frame before. When the box is now another
/// size, the values that read it are resolved again here, before the canvas
/// is laid out at it.
pub(super) fn place(
    store: &mut UiDocumentStore,
    entity: Entity,
    frame_context: &UiFrameContext,
    preferences: UiMediaPreferences,
    time_secs: f64,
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
        resolve_styles_for_canvas(state, media, time_secs);
    }
}

/// Where `target`'s element is in `host`, or `None` while it is not placed: a
/// host that is not laid out in anything itself, a handle the host does not
/// recognise, or an element that is not shown.
fn element_placement(
    host: &MountedUiInstance,
    target: UICanvasMount,
    frame_context: &UiFrameContext,
) -> Option<MountPlacement> {
    canvas_size(host, frame_context)?;
    host.last_layout_size?;
    let node = host.resolve(target.element).ok()?;
    let view = host.view();
    if !view.is_displayed(node) {
        return None;
    }
    let taffy_node = view.nodes[node as usize].taffy_node?;
    let coordinates =
        absolute_node_coordinates(view, &host.layout_tree, &host.inline_layout, node)?;
    let content = content_rect(&host.layout_tree, taffy_node, coordinates.border_box);
    let to_host = Transform::translation(content.x, content.y).then(coordinates.transform);
    let size = [content.width.max(0.0), content.height.max(0.0)];
    let popup_viewport = to_host
        .inverse()
        .map_or([0.0, 0.0, size[0], size[1]], |from_host| {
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
fn canvas_to_window(
    canvas: &MountedUiInstance,
    frame_context: &UiFrameContext,
) -> Option<Transform> {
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
