use super::hydrate_documents;

#[test]
fn hydrate_documents_skips_nil_canvas_asset_ids() {
    let temp = tempfile::tempdir().unwrap();
    let not_a_dir = temp.path().join("not-a-dir");
    std::fs::write(&not_a_dir, b"x").unwrap();
    let mut world = acacia_ecs::World::new();
    world.register_component::<acacia_ui_mount::UICanvas>("UICanvas");
    let entity = world.spawn();
    let canvas = acacia_editor_test_support::ui_fixtures::screen_space_canvas(acacia_loader::Handle::new(
        acacia_core::AssetId::NIL,
    ));
    world.add_component(entity, canvas);

    let loaded = hydrate_documents(&mut world, &not_a_dir).unwrap();
    assert_eq!(loaded, 0);
}
