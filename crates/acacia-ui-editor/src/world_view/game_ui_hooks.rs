//! The game-UI hooks the World View calls, over acacia-ui.

use acacia_core::Entity;
use acacia_ecs::{ActivityPolicy, World};
use acacia_ui_mount::{MountedUIInstance, RenderMode, UICanvas, UIDebugHighlight, UIDocumentStore, UIWorldViews};

use acacia_editor_host::viewport_contract::{GameUIHooks, WorldSpaceCanvas};

const GAME_UI: GameUIHooks = GameUIHooks {
    package: "acacia-ui",
    world_space_canvases,
    element_at,
    element_rect,
    highlight,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(GAME_UI);
}

fn world_space_canvases(world: &World, policy: ActivityPolicy) -> Vec<WorldSpaceCanvas> {
    let mut canvases = Vec::new();
    world.for_each_instance::<UICanvas>(policy, |entity, canvas| {
        if canvas.mode() == RenderMode::WorldSpace {
            canvases.push(WorldSpaceCanvas {
                entity,
                placement: canvas.world_placement().map(|placement| placement.entity()),
                world_size: canvas.world_size().to_array(),
                sort_layer: canvas.sort_layer(),
                sort_order: canvas.sort_order(),
            });
        }
    });
    canvases
}

/// Feed `window_position`, in the preview window's logical pixels, to the
/// shared runtime hit-test, the path the live input system takes with a real
/// cursor, so every render mode resolves through the same path it renders
/// through.
fn element_at(world: &World, window_position: [f32; 2]) -> Option<String> {
    let store = world.get_resource::<UIDocumentStore>()?;
    // A UI-document preview world always mounts exactly one canvas.
    let (_entity, state) = store.iter().next()?;
    let entity = acacia_ui_mount::hit_test_canvas_from_window(world, state, window_position)?;
    data_acacia_id_for(world, state, entity)
}

/// Walk from the hit node up to the nearest ancestor carrying a `acacia-id`
/// and return that id. Authored elements each own one, so a click that lands on
/// an unlabelled descendant (such as a text leaf) still resolves to the labelled
/// element the outline lists. The synthetic root wrapper has no id, so a
/// background click yields `None`.
fn data_acacia_id_for(world: &World, state: &MountedUIInstance, entity: Entity) -> Option<String> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let mut current = Some(entity);
    while let Some(node_entity) = current {
        if let Some(local_id) = view.local_id(node_entity) {
            return Some(local_id.to_owned());
        }
        current = view.parent(node_entity);
    }
    None
}

/// Re-derived from the current layout tree each call, so an id a document
/// edit removed maps to `None`.
fn element_rect(world: &World, acacia_id: &str) -> Option<[f32; 4]> {
    let store = world.get_resource::<UIDocumentStore>()?;
    // A UI-document preview world always mounts exactly one canvas.
    let (_entity, state) = store.iter().next()?;
    selection_highlight_rect(world, state, acacia_id)
}

/// Absolute layout rect of the element carrying `acacia_id`. `None` when no
/// live element carries the id.
fn selection_highlight_rect(world: &World, state: &MountedUIInstance, acacia_id: &str) -> Option<[f32; 4]> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let entity = view
        .pre_order()
        .find(|&entity| view.local_id(entity) == Some(acacia_id))?;

    let rect = state.layout_rect(world, entity)?;
    Some([rect.x(), rect.y(), rect.width(), rect.height()])
}

/// Publish the outline as the editor-only [`UIDebugHighlight`] overlay
/// resource, so the UI paint path outlines it mode-correctly this frame. It
/// never inserts the resource for worlds that carry no UI selection, leaving
/// the world viewport (and shipped games) untouched.
fn highlight(world: &mut World, rect: Option<[f32; 4]>, color: acacia_core::Color, thickness: f32) {
    let has_resource = world.get_resource::<UIDebugHighlight>().is_some();
    if rect.is_none() && !has_resource {
        return;
    }
    if let Some(mut existing) = world.get_resource_mut::<UIDebugHighlight>() {
        existing.rect = rect;
        existing.color = color;
        existing.thickness = thickness;
    } else {
        world.insert_resource(UIDebugHighlight { rect, color, thickness });
    }
}
