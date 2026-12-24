use acacia_ui_api::{UIBindingId, UICollectionFieldId, UICollectionId};

use crate::components::{UICanvasBindings, UICanvasCollections};
use crate::mounted::{UICollectionRecord, UISelectionKey};
use crate::systems::bindings::ui_binding_sync_system;
use crate::systems::layout::ui_layout_system;
use crate::systems::style::ui_style_resolution_system;
use crate::test_support::systems::{canvas, input_canvas, with_canvas_mut};
use crate::{UIBindingValue, presentation_binding, set_presentation_binding};

#[test]
fn bindings_and_collections_sync_via_ecs_change_detection_and_element_api() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><template name=\"item\">",
        "<div id=\"row\" acacia-item-key=\"$key\"><span id=\"name\" acacia-bind-text=\"$item.name\"></span></div>",
        "</template></head><body>",
        "<span id=\"title\" acacia-bind-text=\"title\">Initial</span>",
        "<div id=\"panel\" acacia-bind-hidden=\"hidden\">Panel</div>",
        "<div id=\"badge\" acacia-bind-class=\"badge\">Badge</div>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"item\"></div>",
        "</body></html>",
    );
    let (mut world, entity) = input_canvas(markup, 400, 200);
    let title_id = UIBindingId::from_name("title");
    let hidden_id = UIBindingId::from_name("hidden");
    let badge_id = UIBindingId::from_name("badge");
    let items_id = UICollectionId::from_name("items");
    let name_field = UICollectionFieldId::from_name("name");

    // Initial sync via presentation API preserves immediate read invariants and updates ECS components.
    with_canvas_mut(&mut world, entity, |world, state| {
        assert!(set_presentation_binding(world, state, title_id, UIBindingValue::text("Ready".into())).unwrap());
        assert_eq!(
            presentation_binding(state, title_id).unwrap(),
            Some(UIBindingValue::text("Ready".into()))
        );
        let title_el = state.element_handle(world, "title").unwrap();
        assert_eq!(state.direct_text_content(world, title_el).as_deref(), Some("Ready"));
    });
    let title_slot = canvas(&world, entity).declarations.binding_slot(title_id).unwrap().0 as usize;
    let hidden_slot = canvas(&world, entity).declarations.binding_slot(hidden_id).unwrap().0 as usize;
    let badge_slot = canvas(&world, entity).declarations.binding_slot(badge_id).unwrap().0 as usize;
    assert_eq!(
        world.get::<UICanvasBindings>(entity).unwrap().values[title_slot],
        Some(UIBindingValue::text("Ready".into()))
    );

    // Direct ECS component mutation is picked up by ui_binding_sync_system via Changed<UICanvasBindings>.
    {
        let mut bindings = world.get_component_mut::<UICanvasBindings>(entity).unwrap();
        bindings.values[title_slot] = Some(UIBindingValue::text("Direct ECS".into()));
        bindings.values[hidden_slot] = Some(UIBindingValue::boolean(false));
        bindings.values[badge_slot] = Some(UIBindingValue::text("active".into()));
    }
    ui_binding_sync_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    {
        let state = canvas(&world, entity);
        let title_el = state.element_handle(&world, "title").unwrap();
        let panel_el = state.element_handle(&world, "panel").unwrap();
        let badge_el = state.element_handle(&world, "badge").unwrap();
        assert_eq!(
            state.direct_text_content(&world, title_el).as_deref(),
            Some("Direct ECS")
        );
        assert!(!state.is_hidden_at(&world, panel_el));
        assert!(state.classes_at(&world, badge_el).iter().any(|c| c == "active"));
        assert_eq!(
            presentation_binding(&state, title_id).unwrap(),
            Some(UIBindingValue::text("Direct ECS".into()))
        );
    }

    // Invalid direct ECS write is ignored without corrupting the live element text.
    {
        let mut bindings = world.get_component_mut::<UICanvasBindings>(entity).unwrap();
        bindings.values[title_slot] = Some(UIBindingValue::boolean(true));
    }
    ui_binding_sync_system(&mut world);
    {
        let state = canvas(&world, entity);
        let title_el = state.element_handle(&world, "title").unwrap();
        assert_eq!(
            state.direct_text_content(&world, title_el).as_deref(),
            Some("Direct ECS")
        );
    }

    // Direct ECS mutation of UICanvasCollections drives template cloning and projection.
    let rec = |id: i64, label: &str| {
        UICollectionRecord::new(
            UISelectionKey::Integer(id),
            vec![(name_field, UIBindingValue::text(label.to_owned()))],
        )
    };
    {
        let mut collections = world.get_component_mut::<UICanvasCollections>(entity).unwrap();
        assert!(collections.set_records(items_id, vec![rec(1, "Sword"), rec(2, "Shield")]));
    }
    ui_binding_sync_system(&mut world);
    {
        let state = canvas(&world, entity);
        let list = state.element_handle(&world, "list").unwrap();
        let name_1 = state
            .collection_item_handle(&world, list, &UISelectionKey::Integer(1), "name")
            .unwrap();
        let name_2 = state
            .collection_item_handle(&world, list, &UISelectionKey::Integer(2), "name")
            .unwrap();
        assert_eq!(state.direct_text_content(&world, name_1).as_deref(), Some("Sword"));
        assert_eq!(state.direct_text_content(&world, name_2).as_deref(), Some("Shield"));
    }
}

#[test]
fn a_binding_written_on_the_component_after_a_sync_reaches_the_element() {
    let markup = concat!(
        "<!DOCTYPE html><html><body>",
        "<span id=\"title\" acacia-bind-text=\"title\">Initial</span>",
        "</body></html>",
    );
    let (mut world, entity) = input_canvas(markup, 400, 200);
    let title_id = UIBindingId::from_name("title");
    with_canvas_mut(&mut world, entity, |world, state| {
        assert!(set_presentation_binding(world, state, title_id, UIBindingValue::text("Ready".into())).unwrap());
    });
    let title_slot = canvas(&world, entity).declarations.binding_slot(title_id).unwrap().0 as usize;
    // The sync reads every change made so far, so only the write below is new to the next one.
    ui_binding_sync_system(&mut world);

    world.get_component_mut::<UICanvasBindings>(entity).unwrap().values[title_slot] =
        Some(UIBindingValue::text("Written".into()));
    ui_binding_sync_system(&mut world);

    let state = canvas(&world, entity);
    let title = state.element_handle(&world, "title").unwrap();
    assert_eq!(state.direct_text_content(&world, title).as_deref(), Some("Written"));
}
