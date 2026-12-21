// -----------------------------------------------------------------------
// The published snapshot: declared elements, closed schema
// -----------------------------------------------------------------------

/// A scrolling box with more content than fits, so an element has an extent to
/// publish as well as a box.
const SCROLLER: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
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
    assert_eq!(records[0].element, entity_to_u64(caption));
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
            .resource::<UIDocumentStore>()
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
        UIValueData::Boolean(true.into()),
        "a toggle's value is whether it is checked"
    );
    assert_eq!(
        value(volume),
        UIValueData::Number(4.0),
        "a slider's value is its number"
    );
    let UIValueData::Text(text) = value(caption) else {
        panic!("a label's value is its text");
    };
    assert_eq!(arena_str(published.arena(), text), Some("old"));
    assert_eq!(
        value(group),
        UIValueData::None,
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
        let keys = [UICollectionKey::integer(3), commands.text_key("amber")];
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
            .resource::<UIDocumentStore>()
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
        commands.set_binding(document_instance, UIBindingId::from_name("score"), value)
    });
    frame(&mut world);

    let published = snapshot(&world);
    let record = published.element(score).expect("the element is declared");
    let bindings = published.bindings(record);
    assert_eq!(bindings.len(), 1, "the label binds one slot");
    assert_eq!(bindings[0].binding, UIBindingId::from_name("score"));
    let UIValueData::Text(text) = bindings[0].value.data().expect("the value decodes") else {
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

    queue(&mut world, |commands| {
        commands.declare_access(near);
        commands.set_class(near, "wide", true)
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

    let replacement = acacia_ui_mount::test_support::document(CONTROLS.replace("old", "fresh").as_str());
    assert!(
        UIDocumentStore::with_instance_mut(&mut world, canvas, |world, state| {
            acacia_ui_mount::systems::canvas_sync::replace_canvas_state_document(world, state, &replacement)
        })
        .expect("the canvas is mounted"),
        "the replacement document differs"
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

#[test]
fn a_declared_record_element_is_published_under_the_mount_that_projected_it() {
    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let second = add_canvas(&mut world, COLLECTION_MARKUP, 1);
    let instance = collection_instance(&world, canvas);
    queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 1, "first"),
            wire_record(commands, 2, "second"),
        ];
        commands.replace_collection(
            instance,
            acacia_ui_api::UICollectionId::from_name("rows"),
            &records,
        )
    });
    frame(&mut world);

    // A record's elements sit in a slot range the mount took after its own,
    // so a mount answers for more than one range of declarations.
    let label = collection_element(&world, canvas, 2, "label");
    let list = element(&world, canvas, "list");
    let there = element(&world, second, "list");
    queue(&mut world, |commands| {
        for held in [label, list, there] {
            commands.declare_access(held);
        }
    });
    frame(&mut world);

    let published = snapshot(&world);
    let of = |canvas: Entity| {
        published
            .documents()
            .iter()
            .find(|document| document.canvas == canvas)
            .expect("every mount publishes a document")
            .elements
            .iter()
            .map(|record| u64_to_entity(record.element))
            .collect::<Vec<_>>()
    };
    assert_eq!(of(canvas), [list, label], "in slot order, ranges in the order taken");
    assert_eq!(of(second), [there]);
    let UIValueData::Text(text) = published
        .element(label)
        .expect("the record's label is declared")
        .value
        .data()
        .expect("a published value decodes")
    else {
        panic!("a label's value is its text");
    };
    assert_eq!(arena_str(published.arena(), text), Some("second"));
}

#[test]
fn a_frame_that_changed_nothing_keeps_the_published_documents() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");
    queue(&mut world, |commands| commands.declare_access(caption));
    frame(&mut world);
    let published = snapshot(&world).documents().as_ptr();
    let first = snapshot(&world).frame();

    frame(&mut world);
    let again = snapshot(&world);
    assert_eq!(
        again.documents().as_ptr(),
        published,
        "a frame that applied no command and restyled, laid out and scrolled \
         nothing hands a script the documents it already holds rather than a \
         fresh copy of them"
    );
    assert_eq!(again.frame(), first + 1, "the frame still publishes its number");
    assert!(again.element(caption).is_some());
}

/// One box as wide as the window, so resizing the window moves it.
const WIDE: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#wide { width: 100%; height: 10px; }"#,
    r#"</style></head><body><div id="wide"></div></body></html>"#,
);

#[test]
fn a_box_a_resize_moved_is_republished_without_a_command() {
    let (mut world, canvas) = world(WIDE);
    let wide = element(&world, canvas, "wide");
    queue(&mut world, |commands| commands.declare_access(wide));
    frame(&mut world);
    let width = |world: &World| {
        snapshot(world)
            .element(wide)
            .and_then(|record| record.rect.get())
            .expect("a laid-out declared element has a box")
            .width
            .get()
    };
    assert_eq!(width(&world), 200.0);

    world.resource_mut::<WindowState>().width = 120;
    frame(&mut world);
    assert_eq!(
        width(&world),
        120.0,
        "a layout no command asked for still moves the box a script reads"
    );
}

#[test]
fn a_scroll_no_command_asked_for_is_republished() {
    let (mut world, canvas) = world(SCROLLER);
    let view = element(&world, canvas, "view");
    queue(&mut world, |commands| commands.declare_access(view));
    frame(&mut world);

    // The way a wheel or the host moves a box: on the mount, with nothing in
    // the script's queue.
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

    let published = snapshot(&world);
    let record = published.element(view).expect("the element is declared");
    assert_eq!(
        record.scroll_y, 30.0,
        "a scroll repaints and lays nothing out, and is still news to a reader"
    );
}

#[test]
fn a_selection_and_a_binding_the_host_wrote_are_republished_without_a_command() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<acacia-list-view id="tags" aria-multiselectable="true"></acacia-list-view>"#,
        r#"<label id="score" acacia-bind-text="score">0</label>"#,
        r#"</body></html>"#,
    ));
    let tags = element(&world, canvas, "tags");
    let score = element(&world, canvas, "score");
    queue(&mut world, |commands| {
        commands.declare_access(tags);
        commands.declare_access(score)
    });
    frame(&mut world);

    let write = |world: &mut World, write: &dyn Fn(&mut World, &mut acacia_ui_mount::MountedUIInstance)| {
        UIDocumentStore::with_instance_mut(world, canvas, |world, state| write(world, state))
            .expect("the canvas is mounted");
        frame(world);
    };

    // A slot committed with the text its label already shows changes no
    // element, and still holds something a reader is told.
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
    {
        let published = snapshot(&world);
        let record = published.element(score).expect("the element is declared");
        assert_eq!(
            published.bindings(record).len(),
            1,
            "the slot now holds a value, so the label reads it back"
        );
    }

    // An element with no children restyles nothing when its selection changes.
    write(&mut world, &|world, state| {
        let keys = [acacia_ui_mount::UISelectionKey::Integer(3)];
        assert_eq!(
            acacia_ui_mount::presentation::set_presentation_selected_keys(world, state, tags, &keys),
            Ok(true)
        );
    });
    let published = snapshot(&world);
    let record = published.element(tags).expect("the element is declared");
    assert_eq!(published.selected_keys(record).len(), 1);
}
