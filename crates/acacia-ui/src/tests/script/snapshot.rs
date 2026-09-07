// -----------------------------------------------------------------------
// The published snapshot: declared elements, closed schema
// -----------------------------------------------------------------------

/// A scrolling box with more content than fits, so an element has an extent to
/// publish as well as a box.
const SCROLLER: &str = concat!(
    r#"<html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#view { width: 40px; height: 40px; overflow: scroll; }"#,
    r#"#tall { width: 40px; height: 200px; }"#,
    r#"</style></head><body><div id="view"><div id="tall"></div></div></body></html>"#,
);

#[test]
fn a_snapshot_carries_the_declared_elements_and_no_others() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");
    let switch = element(&world, canvas, "switch");

    queue(&mut world, |commands| commands.declare_access(caption));
    frame(&mut world);

    let published = snapshot(&world);
    assert_eq!(published.documents().len(), 1);
    let records = &published.documents()[0].elements;
    assert_eq!(records.len(), 1, "one declaration is one record");
    assert_eq!(records[0].element, caption);
    assert!(
        published.element(switch).is_none(),
        "an element nobody declared is absent rather than empty, which is what \
         keeps a snapshot a statement about what is being read"
    );
}

#[test]
fn a_declaration_stands_until_it_is_released() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");

    let first = queue(&mut world, |commands| commands.declare_access(caption));
    let again = queue(&mut world, |commands| commands.declare_access(caption));
    assert!(first, "a new declaration is new");
    assert!(!again, "declaring the same element twice declares it once");

    frame(&mut world);
    assert!(snapshot(&world).element(caption).is_some());

    frame(&mut world);
    assert!(
        snapshot(&world).element(caption).is_some(),
        "a declaration is standing, not per-frame"
    );

    let released = queue(&mut world, |commands| commands.release_access(caption));
    assert!(released);
    frame(&mut world);
    assert!(snapshot(&world).element(caption).is_none());
    assert!(
        !queue(&mut world, |commands| commands.release_access(caption)),
        "releasing what was never declared releases nothing"
    );
}

#[test]
fn declaring_an_element_does_not_publish_the_document_around_it() {
    let (mut world, canvas) = world(CONTROLS);
    let menu = element(&world, canvas, "menu");
    queue(&mut world, |commands| commands.declare_access(menu));
    frame(&mut world);

    let published = snapshot(&world);
    let document = &published.documents()[0];
    assert_eq!(document.canvas, canvas);
    assert_eq!(
        document.document_instance,
        world
            .resource::<UiDocumentStore>()
            .get(canvas)
            .expect("the canvas is mounted")
            .document_instance(),
        "a snapshot names the mounted instance it describes"
    );
    assert_eq!(
        document.elements.len(),
        1,
        "the record set is the declared one, whatever the document holds"
    );
}

#[test]
fn a_record_carries_the_control_value_the_element_actually_has() {
    let (mut world, canvas) = world(CONTROLS);
    let switch = element(&world, canvas, "switch");
    let volume = element(&world, canvas, "volume");
    let caption = element(&world, canvas, "caption");
    let group = element(&world, canvas, "group");

    queue(&mut world, |commands| {
        for held in [switch, volume, caption, group] {
            commands.declare_access(held);
        }
        commands.set_checked(switch, true)
    });
    frame(&mut world);

    let published = snapshot(&world);
    let value = |element| {
        published
            .element(element)
            .expect("a declared element publishes a record")
            .value
            .data()
            .expect("a published value decodes")
    };
    assert_eq!(
        value(switch),
        UiValueData::Boolean(true.into()),
        "a toggle's value is whether it is checked"
    );
    assert_eq!(
        value(volume),
        UiValueData::Number(4.0),
        "a slider's value is its number"
    );
    let UiValueData::Text(text) = value(caption) else {
        panic!("a label's value is its text");
    };
    assert_eq!(arena_str(published.arena(), text), Some("old"));
    assert_eq!(
        value(group),
        UiValueData::None,
        "an element holding other elements holds no writable run and no \
         control value, which publishes as none rather than as a refusal"
    );
}

#[test]
fn a_record_carries_the_gates_selection_and_custom_states_of_its_element() {
    let (mut world, canvas) = world(CONTROLS);
    let tags = element(&world, canvas, "tags");
    let busy = acacia_ui_style::intern_custom_state("busy");

    queue(&mut world, |commands| {
        commands.declare_access(tags);
        let keys = [UiCollectionKey::integer(3), commands.text_key("amber")];
        commands.set_selected_keys(tags, &keys);
        commands.set_state(tags, busy, true);
        commands.set_enabled(tags, false)
    });
    frame(&mut world);

    let published = snapshot(&world);
    let record = published.element(tags).expect("the element is declared");
    assert!(!bool::from(record.enabled));
    assert!(bool::from(record.visible));
    assert_eq!(
        record.mounted_generation,
        world
            .resource::<UiDocumentStore>()
            .get(canvas)
            .expect("the canvas is mounted")
            .generation(),
        "a record says which mount it describes, so a stale reader can tell"
    );

    let states = published.custom_states(record);
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].state, busy);
    assert!(bool::from(states[0].enabled));

    let keys = published.selected_keys(record);
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0].integer, 3);
    assert_eq!(arena_str(published.arena(), keys[1].text), Some("amber"));
}

#[test]
fn a_record_carries_the_binding_slots_its_element_reads() {
    let (mut world, canvas) = world(BOUND);
    let score = element(&world, canvas, "score");

    let document_instance = collection_instance(&world, canvas);
    queue(&mut world, |commands| {
        commands.declare_access(score);
        let value = commands.text_value("11");
        commands.set_binding(document_instance, UiBindingId::from_name("score"), value)
    });
    frame(&mut world);

    let published = snapshot(&world);
    let record = published.element(score).expect("the element is declared");
    let bindings = published.bindings(record);
    assert_eq!(bindings.len(), 1, "the label binds one slot");
    assert_eq!(bindings[0].binding, UiBindingId::from_name("score"));
    let UiValueData::Text(text) = bindings[0].value.data().expect("the value decodes") else {
        panic!("the slot holds text");
    };
    assert_eq!(
        arena_str(published.arena(), text),
        Some("11"),
        "a readback is what was committed, read out of the snapshot's arena"
    );
}

#[test]
fn a_slot_nothing_has_committed_into_publishes_nothing() {
    let (mut world, canvas) = world(BOUND);
    let score = element(&world, canvas, "score");
    queue(&mut world, |commands| commands.declare_access(score));
    frame(&mut world);

    let published = snapshot(&world);
    let record = published.element(score).expect("the element is declared");
    assert!(
        published.bindings(record).is_empty(),
        "a slot with no value says only that the document was never told one"
    );
}

#[test]
fn a_record_carries_the_box_this_frame_laid_out_not_the_one_it_started_with() {
    let (mut world, canvas) = world(GEOMETRY);
    let near = element(&world, canvas, "near");
    let width = acacia_ui_style::longhand_id("width").expect("width is a canonical longhand");

    queue(&mut world, |commands| {
        commands.declare_access(near);
        commands.set_style(near, width, crate::tests::px_value(48.0))
    });
    frame(&mut world);

    let published = snapshot(&world);
    let record = published.element(near).expect("the element is declared");
    let rect = record.rect.get().expect("a laid-out element has a box");
    assert_eq!(
        rect.width.get(),
        48.0,
        "the snapshot publishes after layout, so a box carries this frame's \
         own commands rather than the state the frame opened with"
    );
    assert_eq!([rect.x, rect.y], [0.0, 0.0]);
    assert_eq!(rect.window, WINDOW);
}

#[test]
fn a_record_carries_how_far_its_element_has_scrolled_and_how_far_it_can() {
    let (mut world, canvas) = world(SCROLLER);
    let view = element(&world, canvas, "view");
    queue(&mut world, |commands| commands.declare_access(view));
    frame(&mut world);

    let published = snapshot(&world);
    let record = published.element(view).expect("the element is declared");
    assert_eq!([record.scroll_x, record.scroll_y], [0.0, 0.0]);
    assert!(
        record.scroll_extent_y.get() > 0.0,
        "a box holding more than it shows can be scrolled, and says how far"
    );
}

#[test]
fn a_declared_element_of_a_mount_that_is_gone_is_absent_rather_than_stale() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");
    queue(&mut world, |commands| commands.declare_access(caption));
    frame(&mut world);
    assert!(snapshot(&world).element(caption).is_some());

    let replacement = crate::tests::document(CONTROLS.replace("old", "fresh").as_str());
    crate::systems::replace_canvas_state_document(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .expect("the canvas is mounted"),
        &replacement,
    );
    frame(&mut world);

    let published = snapshot(&world);
    assert_eq!(
        published.documents().len(),
        1,
        "the instance is still mounted and still publishes"
    );
    assert!(
        published.element(caption).is_none(),
        "a declaration naming an element the remount retired publishes no \
         record, rather than a record of something that is not there"
    );
}

#[test]
fn a_frame_that_queued_nothing_publishes_no_results() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");

    let read = queue(&mut world, |commands| commands.get_text(caption));
    frame(&mut world);
    assert_eq!(snapshot(&world).command_results().len(), 1);
    assert!(snapshot(&world).result(read).is_some());

    frame(&mut world);
    assert!(
        snapshot(&world).command_results().is_empty(),
        "results belong to the frame that retired them; a quiet frame \
         republishes none of the previous frame's"
    );
}

#[test]
fn the_snapshot_names_the_frame_that_produced_it() {
    let (mut world, _canvas) = world(CONTROLS);
    let first = snapshot(&world).frame();
    frame(&mut world);
    let second = snapshot(&world).frame();
    assert_eq!(
        second,
        first + 1,
        "each frame publishes its own snapshot, stamped with its own number"
    );
}

#[test]
fn every_mounted_instance_publishes_its_own_document_entry() {
    let (mut world, first) = bare_world(CONTROLS, 0);
    let second = add_canvas(&mut world, CONTROLS, 1);
    frame(&mut world);

    let here = element(&world, first, "caption");
    let there = element(&world, second, "caption");
    queue(&mut world, |commands| {
        commands.declare_access(here);
        commands.declare_access(there)
    });
    frame(&mut world);

    let published = snapshot(&world);
    assert_eq!(published.documents().len(), 2);
    for document in published.documents() {
        assert_eq!(
            document.elements.len(),
            1,
            "declarations are global and instances are disjoint, so each \
             declared element appears under exactly one of them"
        );
    }
    assert!(published.element(here).is_some());
    assert!(published.element(there).is_some());
}
