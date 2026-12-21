use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Parent, World};
use acacia_ui_api::{UICollectionFieldId, UICollectionId};

use crate::components::{
    UICanvasBindings, UICanvasCollections, UIComputedStyle, UIControlState, UIElement, UIGeneratedChild, UILayoutState,
    UIPartStyles, UITextState,
};
use crate::ecs_dom::collect_pre_order;
use crate::mounted::{MountedUIInstance, UICollectionRecord, UIDocumentStore, UISelectionKey};
use crate::systems::canvas_sync::replace_canvas_state_document;
use crate::{UIBindingValue, replace_presentation_collection};

const TEMPLATE_MARKUP: &str = concat!(
    "<!DOCTYPE html><html><head><template name=\"row\">",
    "<div id=\"row\" class=\"row\" acacia-item-key=\"$key\" title=\"Hint\">",
    "<span id=\"label\" acacia-bind-text=\"$item.label\"></span>",
    "</div></template></head><body>",
    "<div id=\"list\" acacia-items=\"rows\" acacia-item-template=\"row\"></div>",
    "</body></html>",
);

fn record(id: i64, label: &str) -> UICollectionRecord {
    UICollectionRecord::new(
        UISelectionKey::Integer(id),
        vec![(
            UICollectionFieldId::from_name("label"),
            UIBindingValue::text(label.to_owned()),
        )],
    )
}

#[test]
fn template_prototype_is_detached_clones_fresh_runtime_state_and_tears_down_cleanly() {
    let doc = Arc::new(crate::test_support::document(TEMPLATE_MARKUP));
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    let canvas = world.spawn();
    let mut state = MountedUIInstance::mount(&mut world, canvas, Arc::clone(&doc), None);

    assert_eq!(state.item_templates.len(), 1);
    let proto_root = state.item_templates[0].root;
    let proto_entities = collect_pre_order(&world, proto_root);
    assert_eq!(proto_entities.len(), 2, "row and empty span");
    assert!(world.get::<Parent>(proto_root).is_none());
    for &entity in &proto_entities {
        assert!(world.get::<UIComputedStyle>(entity).is_none());
        assert!(world.get::<UIPartStyles>(entity).is_none());
        assert!(world.get::<UILayoutState>(entity).is_none());
        assert!(world.get::<UIControlState>(entity).is_none());
        assert!(world.get::<UITextState>(entity).is_none());
    }

    let rows = UICollectionId::from_name("rows");
    replace_presentation_collection(
        &mut world,
        &mut state,
        rows,
        vec![record(1, "Alpha"), record(2, "Beta")],
    )
    .unwrap();

    let list = state.element_handle(&world, "list").unwrap();
    let row_a = state
        .collection_item_handle(&world, list, &UISelectionKey::Integer(1), "row")
        .unwrap();
    let row_b = state
        .collection_item_handle(&world, list, &UISelectionKey::Integer(2), "row")
        .unwrap();
    assert_ne!(row_a, proto_root);
    assert_ne!(row_b, proto_root);
    assert_ne!(row_a, row_b);

    for row in [row_a, row_b] {
        assert!(world.get::<UIComputedStyle>(row).is_some());
        assert!(!world.get::<UIComputedStyle>(row).unwrap().styled);
        assert!(world.get::<UIPartStyles>(row).is_some());
        assert_eq!(world.get::<UILayoutState>(row).unwrap().taffy_node, None);
        assert!(world.get::<UIControlState>(row).is_some());
        assert!(world.get::<UITextState>(row).is_some());
    }

    // Mutate runtime state on row_a and confirm row_b and prototype stay clean.
    world.get_component_mut::<UIComputedStyle>(row_a).unwrap().styled = true;
    assert!(!world.get::<UIComputedStyle>(row_b).unwrap().styled);
    assert!(world.get::<UIComputedStyle>(proto_root).is_none());

    // Document swap despawns the old prototype subtree completely.
    let replacement =
        crate::test_support::document("<!DOCTYPE html><html><body><div id=\"empty\"></div></body></html>");
    assert!(replace_canvas_state_document(&mut world, &mut state, &replacement));
    for entity in proto_entities {
        assert!(!world.is_alive(entity), "old prototype entity leaked on swap");
    }

    // Unmount despawns the live root, canvas binding/collection components, and any new prototypes.
    let doc_with_template = Arc::new(crate::test_support::document(TEMPLATE_MARKUP));
    let next_state = MountedUIInstance::mount(&mut world, canvas, doc_with_template, None);
    let next_proto = collect_pre_order(&world, next_state.item_templates[0].root);
    state.unmount(&mut world);
    UIDocumentStore::mount(&mut world, canvas, next_state);
    assert!(world.get::<UICanvasBindings>(canvas).is_some());
    assert!(world.get::<UICanvasCollections>(canvas).is_some());
    assert!(UIDocumentStore::unmount(&mut world, canvas));
    for entity in next_proto {
        assert!(!world.is_alive(entity), "prototype entity leaked on unmount");
    }
    assert!(world.get::<UICanvasBindings>(canvas).is_none());
    assert!(world.get::<UICanvasCollections>(canvas).is_none());
}

#[test]
fn cloning_live_element_skips_generated_children_and_resets_style_cache() {
    let markup = concat!(
        "<!DOCTYPE html><html><body>",
        "<kbd id=\"prompt\" style=\"color: red\" acacia-input-action=\"UI/Submit\"></kbd>",
        "<details id=\"box\"><p>Body</p></details>",
        "<div id=\"tip\" title=\"Helpful\">Hover</div>",
        "</body></html>",
    );
    let mut world = World::new();
    let canvas = world.spawn();
    let mut state = MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(crate::test_support::document(markup)),
        None,
    );

    let kbd = state.element_handle(&world, "prompt").unwrap();
    let details = state.element_handle(&world, "box").unwrap();
    let tip = state.element_handle(&world, "tip").unwrap();

    assert!(state.sync_prompt_image(&mut world, kbd, Some(("glyph-id", "A"))));
    let prompt_img = world.get::<UIElement>(kbd).unwrap().prompt_image.unwrap();
    assert!(world.get::<UIGeneratedChild>(prompt_img).is_some());

    let default_summary = world.get::<UIElement>(details).unwrap().default_summary.unwrap();
    assert!(world.get::<UIGeneratedChild>(default_summary).is_some());

    let tooltip_node = world.get::<UIElement>(tip).unwrap().tooltip_node.unwrap();
    assert!(world.get::<UIGeneratedChild>(tooltip_node).is_some());

    // Populate the OnceLock cache on the original before cloning.
    assert!(world.get::<UIElement>(kbd).unwrap().style_attribute().is_some());

    let cloned_kbd: Entity = world.clone_entity_recursive(kbd, None).unwrap();
    {
        let cloned_kbd_el = world.get::<UIElement>(cloned_kbd).unwrap();
        assert_eq!(cloned_kbd_el.canvas, canvas);
        assert_eq!(cloned_kbd_el.prompt_image, None);
        assert!(cloned_kbd_el.style_attribute.get().is_none());
    }
    assert!(world.get::<UILayoutState>(cloned_kbd).is_none());
    assert!(collect_pre_order(&world, cloned_kbd) == vec![cloned_kbd]);

    let cloned_details = world.clone_entity_recursive(details, None).unwrap();
    assert_eq!(world.get::<UIElement>(cloned_details).unwrap().default_summary, None);
    assert!(
        !collect_pre_order(&world, cloned_details).contains(&default_summary),
        "cloned <details> must skip generated default <summary>"
    );

    let cloned_tip = world.clone_entity_recursive(tip, None).unwrap();
    assert_eq!(world.get::<UIElement>(cloned_tip).unwrap().tooltip_node, None);
    assert!(!collect_pre_order(&world, cloned_tip).contains(&tooltip_node));
}
