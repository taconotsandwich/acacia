// -----------------------------------------------------------------------
// Live DOM state: mount metadata, control facets, layout boxes, isolation
// -----------------------------------------------------------------------

/// A scrolling box with more content than fits, so an element has an extent to
/// report as well as a box.
const SCROLLER: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#view { width: 40px; height: 40px; overflow: scroll; }"#,
    r#"#tall { width: 40px; height: 200px; }"#,
    r#"</style></head><body><div id="view"><div id="tall"></div></div></body></html>"#,
);

/// One box as wide as the window, so resizing the window moves it.
const WIDE: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#wide { width: 100%; height: 10px; }"#,
    r#"</style></head><body><div id="wide"></div></body></html>"#,
);

#[test]
fn a_document_addresses_its_mounted_canvas_and_instance_directly() {
    let (mut world, canvas) = world(CONTROLS);
    let (expected_instance, expected_generation) = {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).expect("the canvas is mounted");
        (state.document_instance(), state.generation())
    };

    let doc = document_from_world(&mut world, canvas);
    assert_eq!(doc.canvas(), canvas);
    assert!(doc.is_mounted());
    assert_eq!(doc.document_instance(), Some(expected_instance));
    assert_eq!(document_generation(&doc), Some(expected_generation));
    assert_eq!(document_window(&doc), Some(WINDOW));

    let menu = doc.get_element_by_id("menu").expect("document authors #menu");
    assert_eq!(doc.get_element(menu.entity()).map(|el| el.entity()), Some(menu.entity()));
    assert!(doc.get_element_by_id("absent").is_none());
}

#[test]
fn dom_elements_report_their_typed_control_values() {
    let (mut world, canvas) = world(CONTROLS);

    {
        let doc = document_from_world(&mut world, canvas);
        let switch = doc.get_element_by_id("switch").unwrap();
        let volume = doc.get_element_by_id("volume").unwrap();
        let caption = doc.get_element_by_id("caption").unwrap();
        let group = doc.get_element_by_id("group").unwrap();

        assert_eq!(switch.set_checked(true), Ok(true));
        assert!(switch.checked(), "a toggle's value is whether it is checked");
        assert_eq!(element_number(&volume), Ok(4.0), "a slider's value is its number");
        assert_eq!(volume.value_as_number(), Some(4.0));
        assert_eq!(caption.text_content(), "old");
        assert_eq!(element_number(&group), Err(UICommandError::WrongValueKind));
        assert!(!group.checked());
        assert_eq!(
            group.text_content(),
            "",
            "an element holding other elements holds no direct writable text run"
        );
    }
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    assert!(doc.get_element_by_id("switch").unwrap().checked());
    assert_eq!(element_number(&doc.get_element_by_id("volume").unwrap()), Ok(4.0));
    assert_eq!(doc.get_element_by_id("caption").unwrap().text_content(), "old");
}

#[test]
fn an_element_reports_its_gates_selection_custom_states_and_mount_generation() {
    let (mut world, canvas) = world(CONTROLS);
    let expected_generation = world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .generation();

    {
        let doc = document_from_world(&mut world, canvas);
        let tags = doc.get_element_by_id("tags").unwrap();
        let keys = [UICollectionKey::Integer(3), UICollectionKey::Text("amber".into())];
        assert_eq!(tags.set_selected_keys(&keys), Ok(true));
        assert_eq!(tags.set_state("busy", true), Ok(true));
        assert_eq!(tags.set_enabled(false), Ok(true));
    }
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    let tags = doc.get_element_by_id("tags").unwrap();
    assert!(!tags.enabled());
    assert!(tags.disabled());
    assert!(tags.check_visibility(SHOWN));
    assert_eq!(document_generation(&doc), Some(expected_generation));
    assert!(tags.get_state("busy"));
    assert!(!tags.get_state("idle"));
    assert_eq!(
        tags.selected_keys(),
        vec![UICollectionKey::Integer(3), UICollectionKey::Text("amber".into())]
    );
}

#[test]
fn a_document_reads_back_committed_binding_slots() {
    let (mut world, canvas) = world(BOUND);
    let score = UIBindingId::from_name("score");

    document_from_world(&mut world, canvas)
        .set_binding(score, UIValue::Text("11".into()))
        .unwrap();
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    assert_eq!(doc.get_binding(score), Ok(Some(UIValue::Text("11".into()))));
    assert_eq!(doc.get_element_by_id("score").unwrap().text_content(), "11");
}

#[test]
fn an_unwritten_binding_slot_reads_back_as_none() {
    let (mut world, canvas) = world(BOUND);
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas).get_binding(UIBindingId::from_name("score")),
        Ok(None),
        "a slot with no value says only that the document was never told one"
    );
}

#[test]
fn a_box_reflects_the_class_change_laid_out_on_the_same_frame() {
    let (mut world, canvas) = world(GEOMETRY);

    frame_with(&mut world, |world| {
        let doc = document_from_world(world, canvas);
        assert_eq!(
            doc.get_element_by_id("near").unwrap().class_list().add("wide"),
            Ok(true)
        );
    });

    let doc = document_from_world(&mut world, canvas);
    let near = doc.get_element_by_id("near").unwrap();
    let rect = element_layout_rect(&near).expect("a laid-out element has a box");
    assert_eq!(
        rect.width, 48.0,
        "layout runs after Update in the same frame, so the box reflects this frame's class change"
    );
    assert_eq!([rect.x, rect.y], [0.0, 0.0]);
    assert_eq!(document_window(&doc), Some(WINDOW));
}

#[test]
fn a_scrollable_element_reports_its_scroll_offset_and_scroll_extent() {
    let (mut world, canvas) = world(SCROLLER);
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    let view = doc.get_element_by_id("view").unwrap();
    assert_eq!(view.scroll_offset(), Vector2::ZERO);
    let extent = element_scroll_extent(&view);
    assert!(
        extent.y > 0.0,
        "a box holding more than it shows can be scrolled, and says how far"
    );
}

#[test]
fn an_element_entity_of_a_remounted_document_no_longer_resolves() {
    let (mut world, canvas) = world(CONTROLS);
    let (before, generation_before) = {
        let doc = document_from_world(&mut world, canvas);
        (
            doc.get_element_by_id("caption").unwrap().entity(),
            document_generation(&doc),
        )
    };

    let replacement = acacia_ui_mount::test_support::document(CONTROLS.replace("old", "fresh").as_str());
    assert!(
        UIDocumentStore::with_instance_mut(&mut world, canvas, |world, state| {
            acacia_ui_mount::systems::canvas_sync::replace_canvas_state_document(world, state, &replacement)
        })
        .expect("the canvas is mounted"),
        "the replacement document differs"
    );
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    assert!(doc.is_mounted());
    assert_ne!(document_generation(&doc), generation_before);
    assert!(
        doc.get_element(before).is_none(),
        "an entity retired by a remount no longer resolves"
    );
    assert_eq!(doc.get_element_by_id("caption").unwrap().text_content(), "fresh");
}

#[test]
fn a_quiet_frame_preserves_mounted_state_and_generation() {
    let (mut world, canvas) = world(CONTROLS);
    let (caption_before, gen_before) = {
        let doc = document_from_world(&mut world, canvas);
        (
            doc.get_element_by_id("caption").unwrap().entity(),
            document_generation(&doc),
        )
    };

    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    assert_eq!(document_generation(&doc), gen_before);
    assert_eq!(
        doc.get_element(caption_before).map(|el| el.entity()),
        Some(caption_before)
    );
}

#[test]
fn every_mounted_canvas_isolates_its_own_document_and_elements() {
    let (mut world, first) = bare_world(CONTROLS, 0);
    let second = add_canvas(&mut world, CONTROLS, 1);
    frame(&mut world);

    let here = document_from_world(&mut world, first)
        .get_element_by_id("caption")
        .unwrap()
        .entity();
    let there = document_from_world(&mut world, second)
        .get_element_by_id("caption")
        .unwrap()
        .entity();
    assert_ne!(here, there);
    assert!(document_from_world(&mut world, first).get_element(there).is_none());
    assert!(document_from_world(&mut world, second).get_element(here).is_none());

    document_from_world(&mut world, first)
        .get_element(here)
        .unwrap()
        .set_text_content("first only")
        .unwrap();
    assert_eq!(
        document_from_world(&mut world, first)
            .get_element(here)
            .unwrap()
            .text_content(),
        "first only"
    );
    assert_eq!(
        document_from_world(&mut world, second)
            .get_element(there)
            .unwrap()
            .text_content(),
        "old"
    );
}

#[test]
fn a_projected_collection_element_belongs_to_the_document_that_projected_it() {
    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let second = add_canvas(&mut world, COLLECTION_MARKUP, 1);
    let collection = UICollectionId::from_name("rows");

    document_from_world(&mut world, canvas)
        .replace_collection(
            collection,
            &[collection_record(1, "first"), collection_record(2, "second")],
        )
        .unwrap();
    frame(&mut world);

    let label_entity = {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element_by_id("list").unwrap();
        let label = doc
            .find_collection_item(&list, &UICollectionKey::Integer(2), "label")
            .unwrap();
        assert_eq!(label.text_content(), "second");
        label.entity()
    };

    assert!(
        document_from_world(&mut world, canvas)
            .get_element(label_entity)
            .is_some()
    );
    assert!(
        document_from_world(&mut world, second)
            .get_element(label_entity)
            .is_none()
    );
}

#[test]
fn a_box_a_resize_moved_is_visible_after_the_next_frame() {
    let (mut world, canvas) = world(WIDE);
    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("wide")
            .unwrap()
            .get_bounding_client_rect()
            .width,
        200.0
    );

    world.resource_mut::<WindowState>().width = 120;
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("wide")
            .unwrap()
            .get_bounding_client_rect()
            .width,
        120.0,
        "a layout no script asked for still moves the box a script reads"
    );
}

#[test]
fn a_host_scroll_is_visible_through_the_document() {
    let (mut world, canvas) = world(SCROLLER);
    let view = element(&world, canvas, "view");

    // The way a wheel or the host moves a box: directly on the mount.
    let moved = UIDocumentStore::with_instance_mut(&mut world, canvas, |world, state| {
        acacia_ui_mount::presentation::try_presentation_set_scroll_offset(
            world,
            state,
            None,
            canvas,
            view,
            [0.0, 30.0],
        )
    })
    .expect("the canvas is mounted");
    assert_eq!(moved, Ok(true));
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("view")
            .unwrap()
            .scroll_offset()
            .y,
        30.0
    );
}

#[test]
fn a_selection_and_a_binding_the_host_wrote_are_visible_through_the_document() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<acacia-list-view id="tags" aria-multiselectable="true"></acacia-list-view>"#,
        r#"<label id="score" acacia-bind-text="score">0</label>"#,
        r#"</body></html>"#,
    ));
    let tags = element(&world, canvas, "tags");

    let write = |world: &mut World, write: &dyn Fn(&mut World, &mut acacia_ui_mount::MountedUIInstance)| {
        UIDocumentStore::with_instance_mut(world, canvas, |world, state| write(world, state))
            .expect("the canvas is mounted");
        frame(world);
    };

    // A slot committed with the text its label already shows changes no
    // element, and still holds a committed value when read back.
    write(&mut world, &|world, state| {
        assert_eq!(
            acacia_ui_mount::presentation::set_presentation_binding(
                world,
                state,
                UIBindingId::from_name("score"),
                acacia_ui_mount::presentation::UIBindingValue::text("0".to_owned()),
            ),
            Ok(false),
            "the label already shows what the slot was told"
        );
    });
    assert_eq!(
        document_from_world(&mut world, canvas).get_binding(UIBindingId::from_name("score")),
        Ok(Some(UIValue::Text("0".into()))),
        "the slot now holds a value, so reading it back returns it"
    );

    // An element with no children restyles nothing when its selection changes.
    write(&mut world, &|world, state| {
        let keys = [acacia_ui_mount::UISelectionKey::Integer(3)];
        assert_eq!(
            acacia_ui_mount::presentation::set_presentation_selected_keys(world, state, tags, &keys),
            Ok(true)
        );
    });
    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("tags")
            .unwrap()
            .selected_keys(),
        vec![UICollectionKey::Integer(3)]
    );
}
