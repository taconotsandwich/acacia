use acacia_editor_host::world_view::contribution_view::ContributionView;
use acacia_editor_test_support::ui_fixtures::{
    PREVIEW_PICK_FIXTURE, drive_preview_ui_systems, loaded_ui_document, screen_space_canvas,
};
use acacia_ui_mount::UIDocumentStore;

use super::*;

#[test]
fn every_canvas_mounts_its_document_again() {
    crate::initialize_editor_registry();
    let mut view = ContributionView::new(256, 256);
    let world = &mut view.app.world;
    let canvas = world.spawn();
    world.add_component(canvas, screen_space_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE)));
    drive_preview_ui_systems(world);
    let mounted = |world: &World| world.resource::<UIDocumentStore>().canvas_entities();
    let root = |world: &World| world.resource::<UIDocumentStore>().get(canvas).unwrap().root();
    assert_eq!(mounted(world), [canvas]);
    let first = root(world);

    assert!(UIDocumentAssets.start_over(world));

    assert!(mounted(world).is_empty());
    drive_preview_ui_systems(world);
    assert_eq!(mounted(world), [canvas]);
    assert_ne!(root(world), first);
}
