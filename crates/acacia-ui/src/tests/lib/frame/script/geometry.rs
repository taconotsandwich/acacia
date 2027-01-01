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
fn focus_within_queries_follow_focus_ancestry() {
    let (mut world, canvas) = world(
        r#"<!DOCTYPE html><html><body>
        <div id="pane"><button id="inside">Inside</button></div>
        <button id="outside">Outside</button>
        </body></html>"#,
    );

    {
        let doc = document_from_world(&mut world, canvas);
        let pane = doc.get_element_by_id("pane").unwrap();
        let inside = doc.get_element_by_id("inside").unwrap();
        let outside = doc.get_element_by_id("outside").unwrap();
        assert_eq!(inside.focus(), Ok(true));
        assert!(element_focus_within(&pane));
        assert!(element_focus_within(&inside));
        assert!(!element_focus_within(&outside));
    }
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        let pane = doc.get_element_by_id("pane").unwrap();
        let inside = doc.get_element_by_id("inside").unwrap();
        let outside = doc.get_element_by_id("outside").unwrap();
        assert!(element_focus_within(&pane));
        assert!(element_focus_within(&inside));
        assert!(!element_focus_within(&outside));

        assert_eq!(outside.focus(), Ok(true));
        assert!(!element_focus_within(&pane));
        assert!(element_focus_within(&outside));
    }
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        let pane = doc.get_element_by_id("pane").unwrap();
        let outside = doc.get_element_by_id("outside").unwrap();
        assert!(!element_focus_within(&pane));
        assert!(element_focus_within(&outside));

        assert_eq!(doc.clear_focus(), Ok(true));
        assert!(!element_focus_within(&outside));
    }
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    assert!(!element_focus_within(&doc.get_element_by_id("outside").unwrap()));
}

#[test]
fn focus_is_taken_cleared_and_moved_through_the_document() {
    let (mut world, canvas) = world(CONTROLS);

    let field_entity = {
        let doc = document_from_world(&mut world, canvas);
        let field = doc.get_element_by_id("field").unwrap();
        assert_eq!(field.focus(), Ok(true));
        assert_eq!(
            doc.active_element().map(|el| el.entity()),
            Some(field.entity()),
            "active_element names the element focus just landed on"
        );
        field.entity()
    };
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        assert_eq!(doc.active_element().map(|el| el.entity()), Some(field_entity));
        assert_eq!(doc.clear_focus(), Ok(true));
        assert!(doc.active_element().is_none());
    }
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        assert!(doc.active_element().is_none());
        let moved = doc.move_focus(UIFocusDirection::Next).map(|el| el.entity());
        assert!(
            moved.is_some(),
            "moving focus on a document with focusable controls lands on one"
        );
        assert_eq!(doc.active_element().map(|el| el.entity()), moved);
    }
}

#[test]
fn focusing_an_element_that_cannot_hold_focus_is_refused() {
    let (mut world, canvas) = world(CONTROLS);
    let doc = document_from_world(&mut world, canvas);
    let caption = doc.get_element_by_id("caption").unwrap();

    assert_eq!(
        caption.focus(),
        Err(UICommandError::PropertyNotWritable),
        "a label is not somewhere keyboard focus can sit, and asking is \
         refused rather than quietly ignored"
    );
}

#[test]
fn a_canvas_command_naming_no_mounted_canvas_is_refused() {
    let (mut world, _canvas) = world(CONTROLS);

    assert_eq!(
        document_from_world(&mut world, Entity::PLACEHOLDER).clear_focus(),
        Err(UICommandError::UnknownElement)
    );
    assert!(
        acacia_ui_mount::presentation_hit_test_window(
            &world,
            &world.resource::<UIDocumentStore>(),
            acacia_core::engine::window_id_from_raw(WINDOW + 9),
            [0.0, 0.0],
        )
        .is_none()
    );
}

#[test]
fn an_element_rect_is_the_box_this_frame_laid_out() {
    let (mut world, canvas) = world(GEOMETRY);
    let doc = document_from_world(&mut world, canvas);
    let far = doc.get_element_by_id("far").unwrap();

    let rect = far.get_bounding_client_rect();
    assert_eq!(document_window(&doc), Some(WINDOW));
    assert_eq!([rect.x, rect.y, rect.width, rect.height], [16.0, 16.0, 16.0, 16.0]);
    assert_eq!(element_layout_rect(&far), Some(rect));
}

#[test]
fn a_hit_test_answers_for_the_document_and_names_what_is_under_the_point() {
    let (mut world, canvas) = world(GEOMETRY);
    let doc = document_from_world(&mut world, canvas);
    let near = doc.get_element_by_id("near").unwrap();
    let far = doc.get_element_by_id("far").unwrap();

    assert_eq!(
        doc.element_from_point(4.0, 4.0).map(|el| el.entity()),
        Some(near.entity())
    );
    assert_eq!(
        doc.element_from_point(20.0, 20.0).map(|el| el.entity()),
        Some(far.entity())
    );
    assert!(
        doc.element_from_point(500.0, 500.0).is_none(),
        "a point over nothing hits no element"
    );
    assert!(doc.element_from_point(f32::NAN, 4.0).is_none());
}

#[test]
fn a_hit_test_reaches_the_canvas_drawn_over_the_others() {
    let (mut world, under) = bare_world(GEOMETRY, 0);
    let over = add_canvas(&mut world, GEOMETRY, 5);
    frame(&mut world);

    let above = document_from_world(&mut world, over)
        .get_element_by_id("near")
        .unwrap()
        .entity();
    let below = document_from_world(&mut world, under)
        .get_element_by_id("near")
        .unwrap()
        .entity();
    assert_ne!(above, below, "two mounts hand out disjoint identities");

    let hit = acacia_ui_mount::presentation_hit_test_window(
        &world,
        &world.resource::<UIDocumentStore>(),
        PRIMARY_WINDOW_ID,
        [4.0, 4.0],
    )
    .expect("the window holds mounted canvases");
    assert_eq!(
        acacia_events::u64_to_entity(hit.element),
        above,
        "a window query meets the canvases in the order a click would"
    );
    assert_eq!(
        document_from_world(&mut world, over)
            .element_from_point(4.0, 4.0)
            .map(|el| el.entity()),
        Some(above)
    );
}

#[test]
fn geometry_read_on_the_frame_a_document_mounts_answers_with_that_frames_layout() {
    // Before the first frame runs, the document has never been laid out.
    let (mut world, canvas) = bare_world(GEOMETRY, 0);
    {
        let doc = document_from_world(&mut world, canvas);
        let far = doc.get_element_by_id("far").unwrap();
        assert_eq!(element_layout_rect(&far), None);
        assert_eq!(doc.clear_focus(), Ok(false));
        assert!(doc.element_from_point(4.0, 4.0).is_none());
    }

    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    let near = doc.get_element_by_id("near").unwrap();
    let far = doc.get_element_by_id("far").unwrap();
    let rect = element_layout_rect(&far).expect("layout settles on the mount frame");
    assert_eq!([rect.x, rect.y, rect.width, rect.height], [16.0, 16.0, 16.0, 16.0]);
    assert_eq!(
        doc.element_from_point(4.0, 4.0).map(|el| el.entity()),
        Some(near.entity())
    );
}
