#[test]
fn a_binding_restores_whatever_was_bound_before() {
    assert!(UIPresentationProxy::bound().is_none());
    let write = set_text(UIElementId::NONE, "recorded");
    let execute_bound = || {
        UIPresentationProxy::bound()
            .expect("a proxy is bound")
            .execute(&write)
            .unwrap();
    };
    let outer = UIPresentationProxy::default();
    let inner = UIPresentationProxy::default();
    let outer_binding = outer.bind();
    {
        let _inner_binding = inner.bind();
        execute_bound();
    }
    execute_bound();
    assert_eq!(inner.take_recorded().len(), 1);
    assert_eq!(outer.take_recorded().len(), 1);
    drop(outer_binding);
    assert!(UIPresentationProxy::bound().is_none());
}

/// The values a `DirectResult` message answers, or the error of each refusal.
fn answers(bytes: &[u8]) -> Vec<Result<UICommandResultValueData, UICommandError>> {
    let message = UIMessage::parse(bytes).expect("the answer is a message");
    let root: UIDirectResult = message.root().expect("a direct result");
    message
        .list(root.results)
        .expect("the results decode")
        .into_iter()
        .map(|result| match result.error.get() {
            Some(error) => Err(error),
            None => Ok(result.value.data().expect("a value decodes")),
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

/// How a command names a canvas.
fn canvas_bits(canvas: Entity) -> u64 {
    (u64::from(canvas.generation()) << 32) | u64::from(canvas.index())
}

#[test]
fn a_proxy_answers_lookups_from_the_facts_forwarded_to_it() {
    let (mut world, canvas) = world(CONTROLS);
    let other = add_canvas(&mut world, CONTROLS, acacia_window::PRIMARY_WINDOW_ID, 1);
    let (_, proxy) = presenting(&world, canvas);
    assert!(proxy.presents(canvas));
    assert!(!proxy.presents(other), "only a presented canvas is forwarded");

    let mounted = instance(&world, canvas);
    let lookup = batch(|writer| {
        vec![
            UIPresentationCommandData::TryGetDocumentInstance(UICommandCanvas {
                command: UICommandId::new(1),
                canvas: canvas_bits(canvas),
            }),
            UIPresentationCommandData::TryGetDocumentInstance(UICommandCanvas {
                command: UICommandId::new(2),
                canvas: canvas_bits(other),
            }),
            UIPresentationCommandData::TryFindElement(UICommandFindElement {
                command: UICommandId::new(3),
                document_instance: mounted,
                authored_id: writer.push_str("caption").unwrap(),
            }),
        ]
    });
    assert_eq!(
        answers(&proxy.execute(&lookup).unwrap()),
        vec![
            Ok(UICommandResultValueData::DocumentInstance(mounted)),
            Err(UICommandError::UnknownElement),
            Ok(UICommandResultValueData::Element(element(&world, canvas, "caption"))),
        ]
    );
    assert!(proxy.take_recorded().is_empty(), "lookups record nothing");
}

#[test]
fn proxy_listener_registration_requires_the_world() {
    use acacia_ui_api::{UICommandListener, UIEventId, UIEventPhase, UIListenerOptions, UIPresentationCommandKind};

    let (world, canvas) = world(CONTROLS);
    let (_, proxy) = presenting(&world, canvas);
    let add = batch(|_| {
        vec![UIPresentationCommandData::AddEventListener(UICommandListener {
            command: UICommandId::new(1),
            element: element(&world, canvas, "go"),
            callback: 1,
            event: UIEventId::Click,
            phase: UIEventPhase::End,
            options: UIListenerOptions {
                capture: false.into(),
                passive: false.into(),
                once: false.into(),
            },
        })]
    });
    assert_eq!(
        proxy.execute(&add),
        Err(crate::UIProxyError::NeedsWorld(UIPresentationCommandKind::AddEventListener))
    );
    assert!(proxy.take_recorded().is_empty());
}

#[test]
fn forwarded_actions_read_on_a_proxy_as_they_read_on_the_owning_world() {
    let (mut world, canvas) = world(CONTROLS);
    let other = add_canvas(&mut world, CONTROLS, acacia_window::PRIMARY_WINDOW_ID, 1);
    let (mut forwarder, proxy) = presenting(&world, canvas);
    let go = element(&world, canvas, "go");
    push_click(&mut world, canvas, go);
    let other_go = element(&world, other, "go");
    push_click(&mut world, other, other_go);

    let forward = forwarder.forward(&world).expect("new actions");
    assert_eq!(forward.actions().len(), 1, "only presented canvases forward");
    proxy.receive(forward);

    let start = UIActionCursor::new(0);
    let owner = world
        .resource::<EngineEventQueue>()
        .read_ui_actions(start, Some(canvas))
        .expect("the owner answers");
    let read = proxy.read_actions(start, Some(canvas)).expect("the proxy answers");
    assert_eq!(read, owner, "the proxy answers the bytes the owner answers");
    let message = UIMessage::parse(&read).expect("the answer is a message");
    let batch: UIActionBatch = message.root().expect("an action batch");
    assert_eq!(message.list(batch.events).expect("the events decode").len(), 1);
}

#[test]
fn proxy_decode_error_preserves_abi_source() {
    let (world, canvas) = world(CONTROLS);
    let (_, proxy) = presenting(&world, canvas);
    let error = proxy.execute(&[0_u8; 2]).unwrap_err();
    assert!(matches!(error, crate::UIProxyError::Decode(_)));
    let source = std::error::Error::source(&error).expect("decode error preserves AbiDecodeError source");
    assert!(source.is::<acacia_ui_api::AbiDecodeError>());
}
