//! A canvas mounted at an element of another canvas.

use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_style::Transform;
use acacia_window::WindowId;

use crate::canvas::UICanvasMount;
use crate::ecs_dom::UIWorldViews;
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
/// layers from the start of the paint they were drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountLayers {
    pub document: u32,
    pub popups: u32,
}

/// Where a mounted canvas sits: the content box of an element of its host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MountPlacement {
    /// The element's entity in its host's document.
    pub node: Entity,
    /// The size of the element's content box in host layout pixels.
    pub size: [f32; 2],
    /// Maps the mounted canvas's space into its host's space.
    pub to_host: Transform,
    /// Maps it onto the host's window in logical window pixels, or `None` when
    /// the host is not a rectangle on a window.
    pub(crate) to_window: Option<Transform>,
    /// Popup viewport in the mounted canvas's own coordinate space.
    pub(crate) popup_viewport: [f32; 4],
}

/// The order canvases are laid out in: every host before the canvases mounted
/// in it, so each mounted canvas reads a box its host placed this frame.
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
pub fn routing_order(world: &World) -> Vec<(WindowId, Vec<Entity>)> {
    world
        .get_resource::<UIDocumentStore>()
        .map_or_else(Vec::new, |store| store_routing_order(&store))
}

/// [`routing_order`] of the canvases in `store`.
pub(crate) fn store_routing_order(store: &UIDocumentStore) -> Vec<(WindowId, Vec<Entity>)> {
    let mut windows: BTreeMap<WindowId, Vec<(u8, i16, Entity)>> = BTreeMap::new();
    let mut mounted: BTreeMap<Entity, Vec<Entity>> = BTreeMap::new();
    for (&entity, state) in store.iter() {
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

fn push_with_mounted(mounted: &BTreeMap<Entity, Vec<Entity>>, canvas: Entity, order: &mut Vec<Entity>) {
    for &inner in mounted.get(&canvas).into_iter().flatten().rev() {
        push_with_mounted(mounted, inner, order);
    }
    order.push(canvas);
}

/// Place the mounted canvas `entity` at its element, where its host was just
/// laid out. A canvas that is not mounted is left as it is.
pub fn place(
    world: &mut World,
    entity: Entity,
    frame_context: &UIFrameContext,
    preferences: UIMediaPreferences,
    _time_secs: f64,
) {
    place_with_motion(world, entity, frame_context, preferences, None);
}

pub(crate) fn place_with_motion(
    world: &mut World,
    entity: Entity,
    frame_context: &UIFrameContext,
    preferences: UIMediaPreferences,
    motion: Option<&mut CanvasMotionBatch>,
) {
    let placement = {
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return;
        };
        let Some(target) = store
            .get(entity)
            .and_then(|state| state.mount)
            .map(|mount| mount.target)
        else {
            return;
        };
        store
            .get(target.host)
            .and_then(|host| element_placement(world, host, target, frame_context))
    };
    UIDocumentStore::with_instance_mut(world, entity, |world, state| {
        let Some(mount) = state.mount.as_mut() else {
            return;
        };
        mount.placement = placement;
        let media = media_for_canvas(state, frame_context, preferences);
        if state.last_style_environment != Some(media) {
            resolve_styles_with_motion(world, state, media, motion);
        }
    });
}

fn element_placement(
    world: &World,
    host: &MountedUIInstance,
    target: UICanvasMount,
    frame_context: &UIFrameContext,
) -> Option<MountPlacement> {
    canvas_size(host, frame_context)?;
    host.last_layout_size?;
    let node = host.resolve(world, target.element).ok()?;
    let views = UIWorldViews::new(world);
    let view = views.tree(host);
    if !view.is_displayed(node) {
        return None;
    }
    let taffy_node = view.taffy_node(node)?;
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

fn canvas_to_window(canvas: &MountedUIInstance, frame_context: &UIFrameContext) -> Option<Transform> {
    if let Some(mount) = &canvas.mount {
        return mount.placement?.to_window;
    }
    let (placement, (viewport_width, viewport_height)) = canvas_window_placement(canvas, frame_context)?;
    let (layout_width, layout_height) = canvas_layout_size(canvas, viewport_width, viewport_height);
    if layout_width <= 0.0 || layout_height <= 0.0 {
        return None;
    }
    Some(
        Transform::scaling(placement[2] / layout_width, placement[3] / layout_height)
            .then(Transform::translation(placement[0], placement[1])),
    )
}
