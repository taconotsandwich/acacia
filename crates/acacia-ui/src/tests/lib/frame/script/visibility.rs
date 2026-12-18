const BOUND_VISIBILITY: &str = r#"<!DOCTYPE html><html><head><style>
    #screen { width: 80px; height: 60px; background-color: red; }
    </style></head><body><div id="screen" acacia-bind-hidden="!shown"></div>
    <div id="plain"></div></body></html>"#;

fn visibility_binding(world: &mut World, canvas: Entity, visible: bool) {
    let instance = world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .document_instance();
    queue(world, |commands| {
        commands.set_binding(
            instance,
            UIBindingId::from_name("shown"),
            UIValue::boolean(visible),
        )
    });
}

fn presented_visibility(world: &World, screen: UIElementId, visible: bool) {
    let published = snapshot(world);
    let record = published.element(screen).unwrap();
    assert_eq!(bool::from(record.visible), visible);
    let rect = record.rect.get();
    assert_eq!(rect.is_some_and(|rect| rect.width.get() > 0.0), visible);
    assert_eq!(rect.is_some_and(|rect| rect.height.get() > 0.0), visible);
}

#[test]
fn unwritten_visibility_binding_is_hidden_on_the_first_frame() {
    let (mut world, canvas) = bare_world(BOUND_VISIBILITY, 0);
    let screen = element(&world, canvas, "screen");
    let plain = element(&world, canvas, "plain");
    queue(&mut world, |commands| {
        commands.declare_access(screen);
        commands.declare_access(plain);
    });
    frame(&mut world);
    presented_visibility(&world, screen, false);
    assert!(bool::from(snapshot(&world).element(plain).unwrap().visible));
}

#[test]
fn visibility_binding_true_is_presented_on_the_frame_it_is_applied() {
    for before_first_frame in [true, false] {
        let (mut world, canvas) = bare_world(BOUND_VISIBILITY, 0);
        let screen = element(&world, canvas, "screen");
        queue(&mut world, |commands| commands.declare_access(screen));
        if !before_first_frame {
            frame(&mut world);
            presented_visibility(&world, screen, false);
        }
        visibility_binding(&mut world, canvas, true);
        frame(&mut world);
        presented_visibility(&world, screen, true);
    }
}

#[test]
fn visibility_binding_false_hides_on_the_frame_it_is_applied() {
    let (mut world, canvas) = bare_world(BOUND_VISIBILITY, 0);
    let screen = element(&world, canvas, "screen");
    queue(&mut world, |commands| commands.declare_access(screen));
    frame(&mut world);
    presented_visibility(&world, screen, false);
    visibility_binding(&mut world, canvas, false);
    frame(&mut world);
    presented_visibility(&world, screen, false);
    visibility_binding(&mut world, canvas, true);
    frame(&mut world);
    presented_visibility(&world, screen, true);
    visibility_binding(&mut world, canvas, false);
    frame(&mut world);
    presented_visibility(&world, screen, false);
}

#[test]
fn visibility_binding_reload_hides_until_the_new_source_is_written() {
    let (mut world, canvas) = bare_world(BOUND_VISIBILITY, 0);
    let screen = element(&world, canvas, "screen");
    queue(&mut world, |commands| commands.declare_access(screen));
    visibility_binding(&mut world, canvas, true);
    frame(&mut world);
    presented_visibility(&world, screen, true);
    for (source, plain) in [
        ("shown", "reloaded"),
        ("replacement", "rebound"),
        ("shown", "plain"),
    ] {
        let replacement = acacia_ui_mount::test_support::document(
            &BOUND_VISIBILITY
                .replace("shown", source)
                .replace("plain", plain),
        );
        assert!(
            acacia_ui_mount::systems::canvas_sync::replace_canvas_state_document(
                world
                    .resource_mut::<UIDocumentStore>()
                    .get_mut(canvas)
                    .unwrap(),
                &replacement,
            ),
            "the replacement document differs"
        );
        let screen = element(&world, canvas, "screen");
        queue(&mut world, |commands| commands.declare_access(screen));
        frame(&mut world);
        presented_visibility(&world, screen, false);
        let instance = world
            .resource::<UIDocumentStore>()
            .get(canvas)
            .unwrap()
            .document_instance();
        queue(&mut world, |commands| {
            commands.set_binding(
                instance,
                UIBindingId::from_name(source),
                UIValue::boolean(true),
            )
        });
        frame(&mut world);
        presented_visibility(&world, screen, true);
    }
}
