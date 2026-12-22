const BOUND_VISIBILITY: &str = r#"<!DOCTYPE html><html><head><style>
    #screen { width: 80px; height: 60px; background-color: red; }
    </style></head><body><div id="screen" acacia-bind-hidden="!shown"></div>
    <div id="plain"></div></body></html>"#;

fn visibility_binding(world: &mut World, canvas: Entity, visible: bool) {
    document_from_world(world, canvas)
        .set_binding(UIBindingId::from_name("shown"), UIValue::Boolean(visible))
        .expect("visibility binding writes");
}

fn presented_visibility(world: &mut World, canvas: Entity, visible: bool) {
    let doc = document_from_world(world, canvas);
    let screen = doc.get_element_by_id("screen").expect("document authors #screen");
    assert_eq!(screen.check_visibility(SHOWN), visible);
    let rect = element_layout_rect(&screen);
    assert_eq!(rect.is_some_and(|rect| rect.width > 0.0), visible);
    assert_eq!(rect.is_some_and(|rect| rect.height > 0.0), visible);
}

#[test]
fn unwritten_visibility_binding_is_hidden_on_the_first_frame() {
    let (mut world, canvas) = bare_world(BOUND_VISIBILITY, 0);
    frame(&mut world);
    presented_visibility(&mut world, canvas, false);
    assert!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("plain")
            .unwrap()
            .check_visibility(SHOWN)
    );
}

#[test]
fn visibility_binding_true_is_presented_on_the_frame_it_is_applied() {
    for before_first_frame in [true, false] {
        let (mut world, canvas) = bare_world(BOUND_VISIBILITY, 0);
        if !before_first_frame {
            frame(&mut world);
            presented_visibility(&mut world, canvas, false);
        }
        visibility_binding(&mut world, canvas, true);
        frame(&mut world);
        presented_visibility(&mut world, canvas, true);
    }
}

#[test]
fn visibility_binding_false_hides_on_the_frame_it_is_applied() {
    let (mut world, canvas) = bare_world(BOUND_VISIBILITY, 0);
    frame(&mut world);
    presented_visibility(&mut world, canvas, false);
    visibility_binding(&mut world, canvas, false);
    frame(&mut world);
    presented_visibility(&mut world, canvas, false);
    visibility_binding(&mut world, canvas, true);
    frame(&mut world);
    presented_visibility(&mut world, canvas, true);
    visibility_binding(&mut world, canvas, false);
    frame(&mut world);
    presented_visibility(&mut world, canvas, false);
}

#[test]
fn visibility_binding_reload_hides_until_the_new_source_is_written() {
    let (mut world, canvas) = bare_world(BOUND_VISIBILITY, 0);
    visibility_binding(&mut world, canvas, true);
    frame(&mut world);
    presented_visibility(&mut world, canvas, true);
    for (source, plain) in [
        ("shown", "reloaded"),
        ("replacement", "rebound"),
        ("shown", "plain"),
    ] {
        let replacement = acacia_ui_mount::test_support::document(
            &BOUND_VISIBILITY.replace("shown", source).replace("plain", plain),
        );
        assert!(
            UIDocumentStore::with_instance_mut(&mut world, canvas, |world, state| {
                acacia_ui_mount::systems::canvas_sync::replace_canvas_state_document(world, state, &replacement)
            })
            .unwrap(),
            "the replacement document differs"
        );
        frame(&mut world);
        presented_visibility(&mut world, canvas, false);
        document_from_world(&mut world, canvas)
            .set_binding(UIBindingId::from_name(source), UIValue::Boolean(true))
            .unwrap();
        frame(&mut world);
        presented_visibility(&mut world, canvas, true);
    }
}
