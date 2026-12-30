//! A canvas pointed at another document mounts it as it would mount a first
//! one: a fresh instance with fresh identities, holding nothing of the old.

use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_events::EngineEventQueue;
use acacia_loader::Handle;
use acacia_window::PRIMARY_WINDOW_ID;

use super::canvas;
use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
use crate::systems::ui_canvas_sync_system;
use crate::test_support::systems::with_canvas_mut;
use crate::{UIDocumentStore, UIHandleRefusal};

const FIRST_PAGE: &str = r#"<!DOCTYPE html><html><body><p id="first-marker">first</p><input id="query">
<div id="menu" popover="auto">menu</div></body></html>"#;

const SECOND_PAGE: &str =
    r#"<!DOCTYPE html><html><body><p id="second-marker">second</p><input id="query"></body></html>"#;

fn page_canvas(document: AssetId) -> UICanvas {
    UICanvas {
        document_id: Handle::new(document),
        mode: RenderMode::ScreenSpaceOverlay,
        frame_mode: crate::CanvasFrameMode::Window,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: PRIMARY_WINDOW_ID,
        sort_layer: SortLayer::new(1),
        sort_order: SortOrder::new(0),
        target_camera: None,
        world_placement: None,
        reference_resolution: [800.0, 600.0],
        screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        integer_scale: false,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
        clock: None,
    }
}

/// A world holding [`FIRST_PAGE`] and [`SECOND_PAGE`], with a canvas that has
/// mounted the first.
fn browser() -> (World, acacia_core::Entity, AssetId, AssetId) {
    let mut world = World::new();
    crate::canvas::register_canvas_components(&mut world);
    world.insert_resource(EngineEventQueue::new());
    world.insert_resource(UIDocumentStore::new());
    let first = AssetId::new();
    let second = AssetId::new();
    let mut assets = crate::UIDocumentAssets::new();
    assets.insert(first, crate::test_support::document(FIRST_PAGE));
    assets.insert(second, crate::test_support::document(SECOND_PAGE));
    world.insert_resource(assets);
    let entity = world.spawn();
    world.add_component(entity, page_canvas(first));
    ui_canvas_sync_system(&mut world);
    (world, entity, first, second)
}

/// Point the canvas at `document` through a handle of its own, as a script
/// setting the canvas's document does.
fn point_at(world: &mut World, entity: acacia_core::Entity, document: AssetId) {
    world.get_component_mut::<UICanvas>(entity).unwrap().document_id = Handle::new(document);
}

/// Run the sync pass in a frame of its own.
fn sync(world: &mut World) {
    world.resource_mut::<EngineEventQueue>().begin_frame();
    ui_canvas_sync_system(world);
}

#[test]
fn a_canvas_pointed_at_another_document_mounts_it_as_a_first_mount() {
    let (mut world, entity, _, second) = browser();
    let (instance, query) = with_canvas_mut(&mut world, entity, |world, state| {
        let query = state.element_handle(world, "query").unwrap();
        crate::set_presentation_text(world, state, query, "typed").unwrap();
        state.focused_node = Some(state.resolve(world, query).unwrap());
        let menu = state.element_handle(world, "menu").unwrap();
        assert!(crate::try_presentation_open_popup(world, state, None, entity, menu, None).unwrap());
        (state.document_instance(), query)
    });

    point_at(&mut world, entity, second);
    sync(&mut world);

    let state = canvas(&world, entity);
    assert!(
        state.element_handle(&world, "second-marker").is_some(),
        "the new document is mounted"
    );
    assert!(
        state.element_handle(&world, "first-marker").is_none(),
        "the old document is gone"
    );
    assert_ne!(state.document_instance(), instance, "the new mount is a fresh instance");
    assert_eq!(state.resolve(&world, query), Err(UIHandleRefusal::Stale));
    assert_eq!(state.focused_node, None, "focus held in the old document is released");
    assert!(state.popups.is_empty(), "popups open in the old document are closed");
    let new_query = state.element_handle(&world, "query").unwrap();
    assert_eq!(crate::presentation_text(&world, &state, new_query).unwrap(), "");
    let instance = state.document_instance();
    drop(state);

    point_at(&mut world, entity, second);
    sync(&mut world);
    assert_eq!(canvas(&world, entity).document_instance(), instance);
}

#[test]
fn a_canvas_pointed_at_a_document_not_yet_loaded_stays_unmounted_until_it_is() {
    let (mut world, entity, first, _) = browser();
    let third = AssetId::new();

    point_at(&mut world, entity, third);
    sync(&mut world);
    assert!(
        !world.resource::<UIDocumentStore>().contains(entity),
        "nothing of the old document stays mounted while the new one loads"
    );

    world
        .resource_mut::<crate::UIDocumentAssets>()
        .insert(third, crate::test_support::document(SECOND_PAGE));
    sync(&mut world);
    assert!(canvas(&world, entity).element_handle(&world, "second-marker").is_some());

    point_at(&mut world, entity, first);
    sync(&mut world);
    assert!(canvas(&world, entity).element_handle(&world, "first-marker").is_some());
}
