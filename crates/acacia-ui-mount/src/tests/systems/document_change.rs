//! A canvas pointed at another document mounts it as it would mount a first
//! one: a fresh instance with fresh identities, holding nothing of the old.

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_events::EngineEventQueue;
use acacia_loader::Handle;
use acacia_ui_api::{UIElementId, UIEventId, UIEventPhase};
use acacia_window::PRIMARY_WINDOW_ID;

use super::canvas;
use crate::action_events::UIActionQueueExt;
use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
use crate::systems::ui_canvas_sync_system;
use crate::{UIDocumentStore, UIHandleRefusal};

const FIRST_PAGE: &str = r#"<!DOCTYPE html><html><body><p id="first-marker">first</p><input id="query">
<div id="menu" popover="auto">menu</div></body></html>"#;

const SECOND_PAGE: &str =
    r#"<!DOCTYPE html><html><body><p id="second-marker">second</p><input id="query"></body></html>"#;

fn page_canvas(document: AssetId) -> UICanvas {
    UICanvas {
        document_id: Handle::new(document),
        mode: RenderMode::ScreenSpaceOverlay,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: PRIMARY_WINDOW_ID,
        sort_layer: 1,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [800.0, 600.0],
        screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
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

/// Run the sync pass in a frame of its own, and return the mount actions it
/// published for `entity`, in order.
fn sync(world: &mut World, entity: acacia_core::Entity) -> Vec<(UIEventPhase, UIElementId)> {
    world.resource_mut::<EngineEventQueue>().begin_frame();
    ui_canvas_sync_system(world);
    world
        .resource::<EngineEventQueue>()
        .current_frame_ui_actions()
        .into_iter()
        .filter(|record| record.canvas == entity && record.event.event == UIEventId::Mount)
        .map(|record| (record.event.phase, record.event.source))
        .collect()
}

#[test]
fn a_canvas_pointed_at_another_document_mounts_it_as_a_first_mount() {
    let (mut world, entity, _, second) = browser();
    let (instance, query) = {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let query = state.element_handle("query").unwrap();
        crate::set_presentation_text(state, query, "typed").unwrap();
        state.focused_node = Some(state.resolve(query).unwrap());
        let menu = state.element_handle("menu").unwrap();
        assert!(crate::try_presentation_open_popup(state, None, entity, menu, None).unwrap());
        (state.document_instance(), query)
    };

    point_at(&mut world, entity, second);
    let mounts = sync(&mut world, entity);

    let state = canvas(&world, entity);
    assert!(
        state.element_handle("second-marker").is_some(),
        "the new document is mounted"
    );
    assert!(
        state.element_handle("first-marker").is_none(),
        "the old document is gone"
    );
    assert_ne!(state.document_instance(), instance, "the new mount is a fresh instance");
    assert_eq!(state.resolve(query), Err(UIHandleRefusal::ForeignInstance));
    assert_eq!(state.focused_node, None, "focus held in the old document is released");
    assert!(state.popups.is_empty(), "popups open in the old document are closed");
    let new_query = state.element_handle("query").unwrap();
    assert_eq!(crate::presentation_text(&state, new_query).unwrap(), "");
    let phases: Vec<UIEventPhase> = mounts.iter().map(|(phase, _)| *phase).collect();
    assert_eq!(phases, [UIEventPhase::End, UIEventPhase::Start]);
    assert!(state.resolve(mounts[0].1).is_err(), "the end names the old instance");
    assert!(state.resolve(mounts[1].1).is_ok(), "the start names the new instance");
    let instance = state.document_instance();
    drop(state);

    point_at(&mut world, entity, second);
    assert_eq!(
        sync(&mut world, entity),
        [],
        "a handle to the same document is no change"
    );
    assert_eq!(canvas(&world, entity).document_instance(), instance);
}

#[test]
fn a_canvas_pointed_at_a_document_not_yet_loaded_stays_unmounted_until_it_is() {
    let (mut world, entity, first, _) = browser();
    let third = AssetId::new();

    point_at(&mut world, entity, third);
    let unmounted = sync(&mut world, entity);
    assert_eq!(unmounted.len(), 1);
    assert_eq!(unmounted[0].0, UIEventPhase::End);
    assert!(
        !world.resource::<UIDocumentStore>().contains(entity),
        "nothing of the old document stays mounted while the new one loads"
    );

    world
        .resource_mut::<crate::UIDocumentAssets>()
        .insert(third, crate::test_support::document(SECOND_PAGE));
    let mounted = sync(&mut world, entity);
    assert_eq!(mounted.len(), 1);
    assert_eq!(mounted[0].0, UIEventPhase::Start);
    assert!(canvas(&world, entity).element_handle("second-marker").is_some());

    point_at(&mut world, entity, first);
    let phases: Vec<UIEventPhase> = sync(&mut world, entity).into_iter().map(|(phase, _)| phase).collect();
    assert_eq!(
        phases,
        [UIEventPhase::End, UIEventPhase::Start],
        "going back mounts the first again"
    );
    assert!(canvas(&world, entity).element_handle("first-marker").is_some());
}
