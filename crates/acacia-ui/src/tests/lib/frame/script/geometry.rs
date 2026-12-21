// -----------------------------------------------------------------------
// Focus and geometry
// -----------------------------------------------------------------------

/// Two boxes at known places, for the queries that ask where something is.
const GEOMETRY: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }"#,
    r#"#near { position: absolute; left: 0; top: 0; width: 16px; height: 16px; }"#,
    r#"#near.wide { width: 48px; }"#,
    r#"#far { position: absolute; left: 16px; top: 16px; width: 16px; height: 16px; }"#,
    r#"</style></head><body><div id="near"></div><div id="far"></div></body></html>"#,
);

#[test]
fn focus_within_queries_and_snapshots_follow_focus_ancestry() {
    let (mut world, canvas) = world(r#"<!DOCTYPE html><html><body>
        <div id="pane"><button id="inside">Inside</button></div>
        <button id="outside">Outside</button>
        </body></html>"#);
    let pane = element(&world, canvas, "pane");
    let inside = element(&world, canvas, "inside");
    let outside = element(&world, canvas, "outside");
    let read = queue(&mut world, |commands| {
        for element in [pane, inside, outside] {
            commands.declare_access(element);
        }
        commands.focus(inside);
        commands.get_focus_within(pane)
    });
    frame(&mut world);
    assert!(served_bool(&world, read));
    {
        let published = snapshot(&world);
        assert!(published.element(pane).unwrap().focus_within.get());
        assert!(published.element(inside).unwrap().focus_within.get());
        assert!(!published.element(outside).unwrap().focus_within.get());
    }
    let read = queue(&mut world, |commands| {
        commands.focus(outside);
        commands.get_focus_within(pane)
    });
    frame(&mut world);
    assert!(!served_bool(&world, read));
    assert!(!snapshot(&world).element(pane).unwrap().focus_within.get());
    assert!(snapshot(&world).element(outside).unwrap().focus_within.get());
    queue(&mut world, |commands| commands.clear_focus(WINDOW));
    frame(&mut world);
    assert!(!snapshot(&world).element(outside).unwrap().focus_within.get());
}

#[test]
fn focus_is_taken_cleared_and_moved_through_the_queue() {
    let (mut world, canvas) = world(CONTROLS);
    let field = element(&world, canvas, "field");

    let taken = queue(&mut world, |commands| {
        commands.declare_access(field);
        commands.focus(field)
    });
    frame(&mut world);
    assert_eq!(served(&world, taken), UICommandResultValueData::None);
    assert_eq!(
        snapshot(&world).documents()[0].focused,
        Some(field),
        "the snapshot names the element the frame left focused"
    );

    queue(&mut world, |commands| commands.clear_focus(WINDOW));
    frame(&mut world);
    assert_eq!(snapshot(&world).documents()[0].focused, None);

    let moved = queue(&mut world, |commands| {
        commands.move_focus(WINDOW, UIFocusDirection::Next)
    });
    frame(&mut world);
    assert!(
        matches!(
            served(&world, moved),
            UICommandResultValueData::Element(_) | UICommandResultValueData::None
        ),
        "moving focus answers with where it landed, or with nothing when the \
         window had nowhere to put it"
    );
}

#[test]
fn focusing_an_element_that_cannot_hold_focus_is_refused() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");

    let refusal = queue(&mut world, |commands| commands.focus(caption));
    frame(&mut world);

    assert_eq!(
        refused(&world, refusal),
        UICommandError::PropertyNotWritable,
        "a label is not somewhere keyboard focus can sit, and asking is \
         refused rather than quietly ignored"
    );
}

#[test]
fn a_window_command_naming_no_mounted_window_is_refused() {
    let (mut world, _canvas) = world(CONTROLS);

    let refusal = queue(&mut world, |commands| commands.clear_focus(WINDOW + 9));
    frame(&mut world);

    assert_eq!(refused(&world, refusal), UICommandError::UnknownElement);
}

#[test]
fn an_element_rect_is_the_box_this_frame_laid_out() {
    let (mut world, canvas) = world(GEOMETRY);
    let far = element(&world, canvas, "far");

    let placed = queue(&mut world, |commands| commands.get_element_rect(far));
    frame(&mut world);

    let UIPropertyValueData::Rect(rect) = served_property(&world, placed) else {
        panic!("a rect query answers with a rect");
    };
    assert_eq!(rect.window, WINDOW);
    assert_eq!(
        [rect.x, rect.y, rect.width.get(), rect.height.get()],
        [16.0, 16.0, 16.0, 16.0]
    );
}

#[test]
fn a_hit_test_answers_for_the_window_and_names_what_is_under_the_point() {
    let (mut world, canvas) = world(GEOMETRY);
    let near = element(&world, canvas, "near");
    let far = element(&world, canvas, "far");

    let (on_near, on_far, off_canvas) = queue(&mut world, |commands| {
        (
            commands.hit_test_window(WINDOW, 4.0, 4.0),
            commands.hit_test_window(WINDOW, 20.0, 20.0),
            commands.hit_test_window(WINDOW, 500.0, 500.0),
        )
    });
    frame(&mut world);

    assert_eq!(hit_element(&world, on_near), Some(near));
    assert_eq!(hit_element(&world, on_far), Some(far));

    let UICommandResultValueData::HitTest(empty) = served(&world, off_canvas) else {
        panic!("a hit test answers with a hit test result");
    };
    assert_eq!(empty.element, 0);
    assert_eq!(
        [empty.window, WINDOW],
        [WINDOW, WINDOW],
        "a point over nothing is an answer about the window, not a refusal"
    );
    assert_eq!([empty.window_x, empty.window_y], [500.0, 500.0]);
}

#[test]
fn a_hit_test_reaches_the_canvas_drawn_over_the_others() {
    let (mut world, under) = bare_world(GEOMETRY, 0);
    let over = add_canvas(&mut world, GEOMETRY, 5);
    frame(&mut world);

    let hit = queue(&mut world, |commands| {
        commands.hit_test_window(WINDOW, 4.0, 4.0)
    });
    frame(&mut world);

    let above = element(&world, over, "near");
    let below = element(&world, under, "near");
    assert_ne!(above, below, "two mounts hand out disjoint identities");
    assert_eq!(
        hit_element(&world, hit),
        Some(above),
        "a window query meets the canvases in the order a click would"
    );
}

#[test]
fn geometry_read_on_the_frame_a_document_mounts_answers_with_that_frames_layout() {
    // No frame has run: the document has never been laid out when the reads
    // are written, so only the layout of the frame they are written in can
    // answer them.
    let (mut world, canvas) = bare_world(GEOMETRY, 0);
    let near = element(&world, canvas, "near");
    let far = element(&world, canvas, "far");

    let (placed, cleared, hit) = queue(&mut world, |commands| {
        (
            commands.get_element_rect(far),
            commands.clear_focus(WINDOW),
            commands.hit_test_window(WINDOW, 4.0, 4.0),
        )
    });
    frame(&mut world);

    let UIPropertyValueData::Rect(rect) = served_property(&world, placed) else {
        panic!("a rect query answers with a rect");
    };
    assert_eq!(
        [rect.x, rect.y, rect.width.get(), rect.height.get()],
        [16.0, 16.0, 16.0, 16.0]
    );
    assert_eq!(hit_element(&world, hit), Some(near));
    let order: Vec<UICommandId> = snapshot(&world)
        .command_results()
        .iter()
        .map(|result| result.command)
        .collect();
    assert_eq!(
        order,
        [placed, cleared, hit],
        "a held read is answered in the place it was written"
    );
}

/// The element a served hit test names, if it named one.
fn hit_element(world: &World, command: UICommandId) -> Option<Entity> {
    match served(world, command) {
        UICommandResultValueData::HitTest(hit) => (hit.element != 0).then(|| u64_to_entity(hit.element)),
        other => panic!("expected a hit test result, got {other:?}"),
    }
}
