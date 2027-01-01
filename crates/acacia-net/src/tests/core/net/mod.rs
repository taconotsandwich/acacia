use super::*;
use crate::SessionRole;
use crate::core::limits::MAX_TRANSPORT_FRAME_BYTES;

#[test]
fn maximum_application_payload_produces_deliverable_transport_frame() {
    let payload = vec![0u8; MAX_APPLICATION_PAYLOAD_BYTES];
    let frame = encode_raw_frame(
        MessageTypeId::from_raw_unchecked(1),
        ChannelKind::ReliableOrdered,
        &payload,
    )
    .expect("the application payload ceiling must be accepted");

    assert_eq!(frame.len(), MAX_TRANSPORT_FRAME_BYTES);

    let oversized = vec![0u8; MAX_APPLICATION_PAYLOAD_BYTES + 1];
    assert!(matches!(
        encode_raw_frame(
            MessageTypeId::from_raw_unchecked(1),
            ChannelKind::ReliableOrdered,
            &oversized
        ),
        Err(NetError::FrameTooLarge(size))
            if size == MAX_TRANSPORT_FRAME_BYTES + 1
    ));
}

#[test]
fn session_generation_advances_monotonically_and_skips_zero_on_wrap() {
    let initial = SessionGeneration::INITIAL;
    assert_eq!(initial.value(), 0);
    assert_eq!(initial, SessionGeneration::default());
    assert_eq!(initial.next().value(), 1);
    assert_eq!(initial.next().next().value(), 2);
    assert_eq!(SessionGeneration(u64::MAX).next().value(), 1);
}

#[test]
fn runtime_survives_panic_in_lock_holder() {
    use crate::core::plugin::{NetPlugin, TransportChoice};
    use crate::core::transport::loopback::LoopbackFabric;
    use acacia_app::App;

    #[derive(Clone, Debug, PartialEq, crate::NetMessage)]
    struct SnapMsg {
        value: u32,
    }

    let m: Arc<Mutex<u32>> = Arc::new(Mutex::new(7));
    let m_clone = m.clone();
    let join = std::thread::spawn(move || {
        let mut g = m_clone.lock().expect("first lock");
        *g = 42;
        panic!("deliberate panic with the lock held");
    });
    let _ = join.join();
    assert!(m.is_poisoned(), "mutex must be poisoned after holder panic");
    let recovered = m.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(*recovered, 42, "inner value survives the panic intact");
    drop(recovered);

    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    let addr = |port: u16| SocketAddr::from(([127, 0, 0, 1], port));
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(500),
        })
        .same_thread();
    plugin.send::<SnapMsg>(ChannelKind::ReliableOrdered);
    app.add_plugin(plugin);
    app.run_once();

    {
        let net = app.world.resource::<NetSession>();
        net.poison_state_for_test();
    }

    app.world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(501), None)
        .expect("listen after poisoned state");
    assert!(
        app.world.resource::<NetSession>().is_server(),
        "is_server should reflect listen()"
    );

    let conn = app
        .world
        .resource::<NetSession>()
        .connect(addr(502))
        .expect("connect after poisoned state");
    let _ = app.world.resource::<NetSession>().connections();
    let _sender = app
        .world
        .resource::<NetSession>()
        .open_sender::<SnapMsg>(ChannelKind::ReliableOrdered)
        .expect("open_sender after poisoned state");
    app.world
        .resource::<NetSession>()
        .disconnect(conn)
        .expect("disconnect after poisoned state");

    for _ in 0..10 {
        app.update();
    }
}
