use super::*;

// ---------------------------------------------------------------------------
// W10 M5: receiver-side frame cap. A hostile peer on a custom transport can
// ship a frame whose declared `payload_len: u32` claims more than
// `MAX_APPLICATION_PAYLOAD_BYTES`. The decoder must reject the header before
// allocating / splitting bytes, regardless of how many payload bytes are
// actually present.
// ---------------------------------------------------------------------------

#[test]
fn codec_rejects_oversize_payload_len_header() {
    use acacia_net::core::codec::{try_decode_frame, FRAME_HEADER_BYTES, MAX_FRAME_BYTES};
    use acacia_net::MAX_APPLICATION_PAYLOAD_BYTES;
    use bytes::{BufMut, Bytes, BytesMut};

    // Craft the bare frame header by hand: flags=0, channel=0, type_id=0,
    // payload_len=MAX_APPLICATION_PAYLOAD_BYTES+1. We deliberately do NOT
    // supply the payload bytes; the cap check must trigger purely on the header.
    let payload_len: u32 = (MAX_APPLICATION_PAYLOAD_BYTES + 1) as u32;
    let mut frame = BytesMut::new();
    frame.put_u8(0); // flags
    frame.put_u8(0); // channel (ReliableOrdered)
    frame.put_u64(0); // type_id
    frame.put_u32(payload_len);
    let mut bytes: Bytes = frame.freeze();

    let err = match try_decode_frame(&mut bytes) {
        Ok(_) => panic!("oversize payload_len must error, not succeed"),
        Err(e) => e,
    };
    match err {
        NetError::FrameTooLarge(n) => {
            assert_eq!(
                n,
                FRAME_HEADER_BYTES + payload_len as usize,
                "FrameTooLarge size should include the codec header"
            );
            assert_eq!(n, MAX_FRAME_BYTES + 1);
        }
        other => panic!("expected FrameTooLarge, got {other:?}"),
    }
}

#[cfg(feature = "replication")]
#[test]
fn encode_full_cache_resource_installed_by_replication_plugin_server() {
    use acacia_net::replication::systems::EncodeFullCache;

    let fabric = LoopbackFabric::new();
    let mut server = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric,
            local: addr(400),
        })
        .same_thread();
    let rep = acacia_net::replication::ReplicationPlugin::server(&plugin);
    server.add_plugin(plugin);
    server.add_plugin(rep);
    server.run_once();

    assert!(
        server.world.get_resource::<EncodeFullCache>().is_some(),
        "EncodeFullCache should be installed by ReplicationPlugin::server (W8.5 A4)"
    );
}

// ---------------------------------------------------------------------------
// W10 M6 regression: a panic inside one lock holder must NOT permanently
// kill the networking subsystem. Every `Mutex::lock().expect("poisoned")`
// in `crates/acacia-net/src/core/` was rewritten to
// `lock().unwrap_or_else(|e| e.into_inner())` so the recovered guard
// gives back the (consistent) inner state and the runtime keeps running.
//
// This test:
//   1. Builds a Net resource through the standard plugin path.
//   2. Deliberately poisons the internal state `Mutex` from a panicking
//      thread (via the `__w10_poison_state_for_test` hidden affordance).
//   3. Asserts that the lock is observably poisoned.
//   4. Asserts that subsequent public `Net` operations (`connect`,
//      `connections`, `is_server`, `open_sender`, `disconnect`) all still
//      succeed and return sensible values.
// ---------------------------------------------------------------------------

#[test]
fn runtime_survives_panic_in_lock_holder() {
    use std::sync::{Arc, Mutex};

    // Step (a): a stand-alone smoke check that the `unwrap_or_else(|e|
    // e.into_inner())` pattern actually recovers the inner value after a
    // panicked holder. If this ever regresses to `expect`, the assertion
    // below would not be reachable -- we'd panic on the second `lock()`.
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

    // Step (b): build a real Net resource. We do not need an actual peer;
    // the loopback fabric is sufficient to wire the plugin all the way
    // through.
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(500),
        })
        .same_thread();
    plugin.send::<SnapMsg>(ChannelKind::ReliableOrdered);
    app.add_plugin(plugin);
    app.run_once();

    // Step (c): poison `Net::state` through the hidden affordance. After
    // this the internal mutex is in the `Err(PoisonError)` state.
    {
        let net = app.world.resource::<Net>();
        net.__w10_poison_state_for_test();
    }

    // Step (d): every public Net call below internally takes
    // `state.lock()`. Before the W10 fix these would `.expect("net state
    // poisoned")` and abort; after the fix they recover and proceed.

    // listen() flips `is_server` while holding the lock.
    app.world
        .resource::<Net>()
        .listen(addr(501))
        .expect("listen after poisoned state");
    assert!(
        app.world.resource::<Net>().is_server(),
        "is_server should reflect listen()"
    );

    // connect() locks the state to check `pending_dials` and to insert.
    let conn = app
        .world
        .resource::<Net>()
        .connect(addr(502))
        .expect("connect after poisoned state");

    // connections() locks state to clone the connection list.
    let conns_before_pump = app.world.resource::<Net>().connections();
    // The just-issued connect has not yet surfaced a Connected event, so
    // the connections() snapshot may not contain `conn` yet, but the call
    // must succeed.
    let _ = conns_before_pump;

    // open_sender() locks state in `register`.
    let _sender = app
        .world
        .resource::<Net>()
        .open_sender::<SnapMsg>(ChannelKind::ReliableOrdered)
        .expect("open_sender after poisoned state");

    // disconnect() does not lock state directly, but it routes through
    // the runtime; we still call it to make sure nothing further wedges.
    app.world.resource::<Net>().disconnect(conn);

    // Pump a few ticks so the drain/flush systems exercise the
    // `pumper.lock()` site (which was also converted). If any of them
    // had retained `.expect("...poisoned")` on a now-poisoned lock the
    // pump would panic.
    for _ in 0..10 {
        app.update();
    }
}
