// -----------------------------------------------------------------------
// Presenting from a thread without the world: recorded writes, forwarded
// facts and actions
// -----------------------------------------------------------------------

/// A canvas a proxy presents into: one writable text run and one button.
const PRESENTED: &str = concat!(
    r#"<!DOCTYPE html><html><body>"#,
    r#"<label id="note">old</label>"#,
    r#"<button id="go">Go</button>"#,
    r#"</body></html>"#,
);

/// The values a `DirectResult` message answers, or the error of each refusal.
fn answers(bytes: &[u8]) -> Vec<Result<UICommandResultValueData, UICommandError>> {
    let message = acacia_ui_api::UIMessage::parse(bytes).unwrap();
    let root = message
        .root::<acacia_ui_api::UIDirectResult>()
        .expect("a direct result");
    message
        .list(root.results)
        .unwrap()
        .into_iter()
        .map(|result| match result.error.get() {
            Some(error) => Err(error),
            None => Ok(result.value.data().unwrap()),
        })
        .collect()
}

/// A proxy holding what the owning thread forwards for `canvas`.
fn presenting(world: &World, canvas: Entity) -> (UIPresentationForwarder, UIPresentationProxy) {
    let mut forwarder = UIPresentationForwarder::default();
    forwarder.present(canvas);
    let proxy = UIPresentationProxy::default();
    proxy.receive(forwarder.forward(world).expect("the first delivery"));
    (forwarder, proxy)
}

/// The handle the proxy answers for `authored_id` on `canvas`, found the way
/// a managed caller finds one: the document instance, then the element.
fn proxied_element(proxy: &UIPresentationProxy, canvas: Entity, authored_id: &str) -> UIElementId {
    let bits = (u64::from(canvas.generation()) << 32) | u64::from(canvas.index());
    let instance = batch(|_| {
        vec![acacia_ui_api::UIPresentationCommandData::TryGetDocumentInstance(
            acacia_ui_api::UICommandCanvas {
                command: UICommandId::new(1),
                canvas: bits,
            },
        )]
    });
    let Ok(UICommandResultValueData::DocumentInstance(instance)) =
        answers(&proxy.execute(&instance).unwrap())[0]
    else {
        panic!("the proxy knows the canvas's document");
    };
    let lookup = batch(|writer| {
        vec![acacia_ui_api::UIPresentationCommandData::TryFindElement(
            acacia_ui_api::UICommandFindElement {
                command: UICommandId::new(2),
                document_instance: instance,
                authored_id: writer.push_str(authored_id).unwrap(),
            },
        )]
    });
    let Ok(UICommandResultValueData::Element(element)) =
        answers(&proxy.execute(&lookup).unwrap())[0]
    else {
        panic!("the proxy knows the element");
    };
    element
}

/// The command reading `element`'s text.
fn read_text(command: u64, element: UIElementId) -> acacia_ui_api::UIPresentationCommandData {
    acacia_ui_api::UIPresentationCommandData::ReadControlProperty(acacia_ui_api::UICommandTargetProperty {
        command: UICommandId::new(command),
        element,
        property: acacia_ui_api::UIPropertyId::TEXT,
    })
}

#[test]
fn a_write_recorded_by_a_proxy_changes_the_world_once_applied() {
    let (mut world, canvas) = world(PRESENTED);
    let (_, proxy) = presenting(&world, canvas);
    let note = proxied_element(&proxy, canvas, "note");
    assert_eq!(note, element(&world, canvas, "note"));
    assert!(
        proxy.take_recorded().is_empty(),
        "lookups are answered here and record nothing"
    );

    let answer = proxy.execute(&set_text(note, "new")).unwrap();
    assert_eq!(answers(&answer), vec![Ok(UICommandResultValueData::None)]);
    let recorded = proxy.take_recorded();
    assert_eq!(recorded.len(), 1);
    assert!(proxy.take_recorded().is_empty(), "a batch is handed over once");
    let text = |world: &World| {
        acacia_ui_mount::presentation_text(
            world.resource::<UIDocumentStore>().get(canvas).unwrap(),
            note,
        )
        .unwrap()
        .to_owned()
    };
    assert_eq!(text(&world), "old", "the proxy never touches the world");

    apply_presentation_messages(&world, &recorded);
    frame(&mut world);
    assert_eq!(text(&world), "new");
}

#[test]
fn a_batch_reading_the_live_presentation_is_refused_whole() {
    let (world, canvas) = world(PRESENTED);
    let (_, proxy) = presenting(&world, canvas);
    let note = proxied_element(&proxy, canvas, "note");
    let read = batch(|writer| {
        vec![
            write_text(1, note, writer.push_str("never").unwrap()),
            read_text(2, note),
        ]
    });
    assert_eq!(
        proxy.execute(&read),
        Err(UIProxyError::NeedsWorld(
            acacia_ui_api::UIPresentationCommandKind::ReadControlProperty
        ))
    );
    assert!(
        proxy.take_recorded().is_empty(),
        "nothing of a refused batch is recorded"
    );
}

#[test]
fn a_proxy_presents_only_the_canvases_forwarded_to_it_while_they_live() {
    let (mut world, canvas) = world(PRESENTED);
    let other = add_canvas(&mut world, PRESENTED, 1);
    let (mut forwarder, proxy) = presenting(&world, canvas);
    assert!(proxy.presents(canvas));
    assert!(!proxy.presents(other));
    assert!(
        forwarder.forward(&world).is_none(),
        "nothing changed, so nothing is delivered"
    );

    world.despawn(canvas);
    proxy.receive(forwarder.forward(&world).expect("the canvas went away"));
    assert!(!proxy.presents(canvas));
}

#[test]
fn forwarded_actions_read_on_a_proxy_as_they_read_on_the_owning_world() {
    let (mut world, canvas) = world(PRESENTED);
    let other = add_canvas(&mut world, PRESENTED, 1);
    let (mut forwarder, proxy) = presenting(&world, canvas);
    let go = element(&world, canvas, "go");
    push_click(&mut world, canvas, go);
    let other_go = element(&world, other, "go");
    push_click(&mut world, other, other_go);
    push_text(&mut world, canvas, go, "typed");

    let forward = forwarder.forward(&world).expect("new actions");
    assert_eq!(forward.actions().len(), 2, "only presented canvases forward");
    proxy.receive(forward);
    let start = acacia_ui_api::UIActionCursor::new(0);
    let owner = world
        .resource::<acacia_events::EngineEventQueue>()
        .read_ui_actions(start, Some(canvas))
        .unwrap();
    assert_eq!(
        proxy.read_actions(start, Some(canvas)).unwrap(),
        owner,
        "the proxy answers the bytes the owner answers"
    );
    assert!(forwarder.forward(&world).is_none(), "each action goes once");

    // Retirement on the owner is retirement on the proxy: once the stream no
    // longer serves the first frame, neither does the proxy.
    for _ in 0..acacia_ui_mount::action_events::UI_RETAINED_ACTION_FRAMES {
        frame(&mut world);
    }
    push_click(&mut world, canvas, go);
    proxy.receive(forwarder.forward(&world).expect("a later action"));
    let owner = world
        .resource::<acacia_events::EngineEventQueue>()
        .read_ui_actions(start, Some(canvas))
        .unwrap();
    assert_eq!(proxy.read_actions(start, Some(canvas)).unwrap(), owner);
}

/// One read the way a window reads each frame: the cursor moves on to what the
/// answer names next, and the answer says how many actions it carried.
fn read_forwarded(
    proxy: &UIPresentationProxy,
    canvas: Entity,
    cursor: &mut acacia_ui_api::UIActionCursor,
) -> usize {
    let bytes = proxy.read_actions(*cursor, Some(canvas)).unwrap();
    let message = acacia_ui_api::UIMessage::parse(&bytes).unwrap();
    let batch = message.root::<acacia_ui_api::UIActionBatch>().unwrap();
    assert!(
        batch.error.get().is_none(),
        "a reader that read every frame has not overrun"
    );
    *cursor = batch.next_cursor;
    message.list(batch.events).unwrap().len()
}

#[test]
fn an_action_after_a_quiet_stretch_reaches_the_reader_that_kept_up() {
    let (mut world, canvas) = world(PRESENTED);
    let other = add_canvas(&mut world, PRESENTED, 1);
    let (mut forwarder, proxy) = presenting(&world, canvas);
    let mut cursor = acacia_ui_api::UIActionCursor::new(0);
    read_forwarded(&proxy, canvas, &mut cursor);

    // A canvas the proxy does not present moves the stream on, and the frames
    // holding its action retire while the presented canvas stays quiet.
    let other_go = element(&world, other, "go");
    push_click(&mut world, other, other_go);
    for _ in 0..=acacia_ui_mount::action_events::UI_RETAINED_ACTION_FRAMES {
        if let Some(forward) = forwarder.forward(&world) {
            proxy.receive(forward);
        }
        assert_eq!(read_forwarded(&proxy, canvas, &mut cursor), 0);
        frame(&mut world);
    }

    let go = element(&world, canvas, "go");
    push_click(&mut world, canvas, go);
    proxy.receive(forwarder.forward(&world).expect("the click"));
    assert_eq!(
        read_forwarded(&proxy, canvas, &mut cursor),
        1,
        "the click reaches the window"
    );
}
