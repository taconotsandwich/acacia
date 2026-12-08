use std::sync::Arc;

use acacia_ecs::World;
use acacia_ui_mount::{
    MountedUiInstance, UiDocumentStore,
    systems::{layout::ui_layout_system, style::ui_style_resolution_system},
};

use super::extract_designer_elements;

#[test]
fn extract_designer_elements_walks_laid_out_dom_nodes() {
    let html = r#"<html><body><div data-acacia-id="root" id="root" style="width: 120px;">ok</div></body></html>"#;
    let document = acacia_editor_test_support::ui_documents::document(html);
    let mut world = World::new();
    let canvas = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(canvas, MountedUiInstance::new(Arc::new(document), None));
    world.insert_resource(store);

    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let elements = extract_designer_elements(world.resource::<UiDocumentStore>().get(canvas).unwrap());
    assert!(elements.iter().any(|el| el.id == "root" && el.rect[2] >= 120.0));
}
