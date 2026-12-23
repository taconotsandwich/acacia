use super::*;
use std::time::Duration;

fn addr(p: u16) -> SocketAddr {
    format!("127.0.0.1:{p}").parse().unwrap()
}

#[test]
fn connect_handshake_drains() {
    let fabric = LoopbackFabric::new();
    let mut a = fabric.endpoint(addr(1));
    let mut b = fabric.endpoint(addr(2));
    let _id = Transport::connect(&mut a, addr(2)).unwrap();

    let mut events_a = Vec::new();
    let mut ctx = TransportContext::new(&mut events_a, Duration::from_millis(0));
    a.poll(&mut ctx);
    assert!(matches!(events_a[0], TransportEvent::Connected { .. }));

    let mut events_b = Vec::new();
    let mut ctx = TransportContext::new(&mut events_b, Duration::from_millis(0));
    b.poll(&mut ctx);
    assert!(matches!(events_b[0], TransportEvent::Connected { .. }));
}

#[test]
fn send_round_trip() {
    let fabric = LoopbackFabric::new();
    let mut a = fabric.endpoint(addr(10));
    let mut b = fabric.endpoint(addr(11));
    let id = Transport::connect(&mut a, addr(11)).unwrap();
    // Drain b's connected event so we know the conn id.
    let mut events_b = Vec::new();
    let mut ctx = TransportContext::new(&mut events_b, Duration::from_millis(0));
    b.poll(&mut ctx);
    let _b_conn = match &events_b[0] {
        TransportEvent::Connected { conn, .. } => *conn,
        _ => panic!("expected Connected"),
    };

    a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"hi"))
        .unwrap();
    let mut events_b = Vec::new();
    let mut ctx = TransportContext::new(&mut events_b, Duration::from_millis(0));
    b.poll(&mut ctx);
    let received = events_b.iter().find_map(|e| match e {
        TransportEvent::Received { bytes, .. } => Some(bytes.clone()),
        _ => None,
    });
    assert_eq!(received.unwrap(), Bytes::from_static(b"hi"));
}

#[test]
fn separate_fabrics_carry_the_same_addresses_without_crossing() {
    let sent = [Bytes::from_static(b"first"), Bytes::from_static(b"second")];
    let mut pairs = sent.clone().map(|payload| {
        let fabric = LoopbackFabric::new();
        (fabric.endpoint(addr(10)), fabric.endpoint(addr(11)), payload)
    });
    for (a, _, payload) in &mut pairs {
        let id = Transport::connect(a, addr(11)).unwrap();
        a.send(id, ChannelKind::ReliableOrdered, payload.clone()).unwrap();
    }

    for (_, b, payload) in &mut pairs {
        let mut events = Vec::new();
        let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
        b.poll(&mut ctx);
        let received: Vec<Bytes> = events
            .into_iter()
            .filter_map(|event| match event {
                TransportEvent::Received { bytes, .. } => Some(bytes),
                _ => None,
            })
            .collect();
        assert_eq!(received, std::slice::from_ref(payload));
    }
}

#[test]
fn faulty_loopback_drops_every_nth_send() {
    let fabric = LoopbackFabric::new();
    let mut a = fabric.faulty_endpoint(addr(12), LoopbackFaults::drop_every(2));
    let mut b = fabric.endpoint(addr(13));
    let id = Transport::connect(&mut a, addr(13)).unwrap();
    let mut connected = Vec::new();
    let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
    a.poll(&mut ctx);
    let mut connected = Vec::new();
    let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
    b.poll(&mut ctx);

    a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"one"))
        .unwrap();
    a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"two"))
        .unwrap();
    a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"three"))
        .unwrap();

    let mut events = Vec::new();
    let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
    b.poll(&mut ctx);
    let payloads: Vec<Bytes> = events
        .iter()
        .filter_map(|ev| match ev {
            TransportEvent::Received { bytes, .. } => Some(bytes.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(payloads, vec![Bytes::from_static(b"one"), Bytes::from_static(b"three")]);
}

#[test]
fn faulty_loopback_reorders_adjacent_pairs() {
    let fabric = LoopbackFabric::new();
    let mut a = fabric.faulty_endpoint(addr(14), LoopbackFaults::reorder_pairs());
    let mut b = fabric.endpoint(addr(15));
    let id = Transport::connect(&mut a, addr(15)).unwrap();
    let mut connected = Vec::new();
    let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
    a.poll(&mut ctx);
    let mut connected = Vec::new();
    let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
    b.poll(&mut ctx);

    a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"one"))
        .unwrap();
    a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"two"))
        .unwrap();

    let mut events = Vec::new();
    let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
    b.poll(&mut ctx);
    let payloads: Vec<Bytes> = events
        .iter()
        .filter_map(|ev| match ev {
            TransportEvent::Received { bytes, .. } => Some(bytes.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(payloads, vec![Bytes::from_static(b"two"), Bytes::from_static(b"one")]);
}

#[test]
fn faulty_loopback_duplicates_every_nth_send() {
    let fabric = LoopbackFabric::new();
    let mut a = fabric.faulty_endpoint(addr(18), LoopbackFaults::duplicate_every(2));
    let mut b = fabric.endpoint(addr(19));
    let id = Transport::connect(&mut a, addr(19)).unwrap();
    let mut connected = Vec::new();
    let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
    a.poll(&mut ctx);
    let mut connected = Vec::new();
    let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
    b.poll(&mut ctx);

    a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"one"))
        .unwrap();
    a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"two"))
        .unwrap();

    let mut events = Vec::new();
    let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
    b.poll(&mut ctx);
    let payloads: Vec<Bytes> = events
        .iter()
        .filter_map(|ev| match ev {
            TransportEvent::Received { bytes, .. } => Some(bytes.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        payloads,
        vec![
            Bytes::from_static(b"one"),
            Bytes::from_static(b"two"),
            Bytes::from_static(b"two")
        ]
    );
}

#[test]
fn faulty_loopback_delays_by_local_polls() {
    let fabric = LoopbackFabric::new();
    let mut a = fabric.faulty_endpoint(addr(16), LoopbackFaults::delayed(2));
    let mut b = fabric.endpoint(addr(17));
    let id = Transport::connect(&mut a, addr(17)).unwrap();
    let mut connected = Vec::new();
    let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
    a.poll(&mut ctx);
    let mut connected = Vec::new();
    let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
    b.poll(&mut ctx);

    a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"late"))
        .unwrap();

    let mut events = Vec::new();
    let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
    b.poll(&mut ctx);
    assert!(events.iter().all(|ev| !matches!(ev, TransportEvent::Received { .. })));

    let mut ignored = Vec::new();
    let mut ctx = TransportContext::new(&mut ignored, Duration::from_millis(0));
    a.poll(&mut ctx);
    let mut ignored = Vec::new();
    let mut ctx = TransportContext::new(&mut ignored, Duration::from_millis(0));
    a.poll(&mut ctx);

    let mut events = Vec::new();
    let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
    b.poll(&mut ctx);
    let received = events.iter().find_map(|ev| match ev {
        TransportEvent::Received { bytes, .. } => Some(bytes.clone()),
        _ => None,
    });
    assert_eq!(received, Some(Bytes::from_static(b"late")));
}

/// Regression test for B8 (W4.5): when one local endpoint has two
/// concurrent connections to the same remote, `send` must route each
/// payload to the correct *paired* remote conn id rather than picking
/// nondeterministically by stored peer address.
#[test]
fn multi_connection_routes_correctly() {
    let fabric = LoopbackFabric::new();
    let mut a = fabric.endpoint(addr(20));
    let mut b = fabric.endpoint(addr(21));

    // Two concurrent connections from a -> b.
    let id1 = Transport::connect(&mut a, addr(21)).unwrap();
    let id2 = Transport::connect(&mut a, addr(21)).unwrap();
    assert_ne!(id1, id2);

    // Drain b's Connected events to observe the two distinct peer conn
    // ids (in arrival order).
    let mut events_b = Vec::new();
    let mut ctx = TransportContext::new(&mut events_b, Duration::from_millis(0));
    b.poll(&mut ctx);
    let mut peer_conns: Vec<LoopbackConnId> = events_b
        .iter()
        .filter_map(|e| match e {
            TransportEvent::Connected { conn, .. } => Some(*conn),
            _ => None,
        })
        .collect();
    peer_conns.sort();
    assert_eq!(peer_conns.len(), 2);

    // Send distinguishable payloads on each connection.
    a.send(id1, ChannelKind::ReliableOrdered, Bytes::from_static(b"one"))
        .unwrap();
    a.send(id2, ChannelKind::ReliableOrdered, Bytes::from_static(b"two"))
        .unwrap();

    let mut events_b = Vec::new();
    let mut ctx = TransportContext::new(&mut events_b, Duration::from_millis(0));
    b.poll(&mut ctx);

    // Each conn id received exactly its own payload.
    let received: std::collections::HashMap<LoopbackConnId, Bytes> = events_b
        .iter()
        .filter_map(|e| match e {
            TransportEvent::Received { conn, bytes, .. } => Some((*conn, bytes.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(received.len(), 2);
    // Map a-side ids to b-side ids via the documented invariant: the
    // initiator gets the "smaller" id and its peer the next one. We
    // assert that each unique b-side conn got exactly one *distinct*
    // payload (the routing was deterministic and matched), regardless
    // of which is which.
    let mut payloads: Vec<Bytes> = received.values().cloned().collect();
    payloads.sort();
    assert_eq!(payloads, vec![Bytes::from_static(b"one"), Bytes::from_static(b"two")]);
}
