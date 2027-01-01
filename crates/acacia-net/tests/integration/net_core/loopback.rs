use super::support::*;
use super::{ConflictMsg, Numbered, SnapMsg, UnknownMsg};
use acacia_net::SessionRole;
use acacia_net::engine::NetSessionEngine as _;
use acacia_net::engine::connection_id;
use acacia_net::engine::{NetMessageEngine, send_raw};

// ---------------------------------------------------------------------------
// Loopback ReliableOrdered: 1000 messages, asserted in-order.
// ---------------------------------------------------------------------------

#[test]
fn loopback_reliable_ordered_in_order_1000() {
    let fabric = LoopbackFabric::new();

    // Build server.
    let mut server = App::new();
    let server_plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(1),
        })
        .same_thread();
    server_plugin.recv::<Numbered>(ChannelKind::ReliableOrdered);
    server.add_plugin(server_plugin);
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(1), None)
        .expect("start server");

    // Build client.
    let mut client = App::new();
    let client_plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(2),
        })
        .same_thread();
    let ping_tx_handle = client_plugin.send::<Numbered>(ChannelKind::ReliableOrdered);
    client.add_plugin(client_plugin);
    let ping_tx: Sender<Numbered> = ping_tx_handle.get();

    // Schedule a tick so build runs once + drain runs once.
    server.run_once();
    client.run_once();

    // Connect from client to server's address (the fabric routes by
    // address).
    let _conn = client.world.resource::<NetSession>().connect(addr(1)).expect("connect");

    // Pump until the client is informed about Connected.
    for _ in 0..50 {
        server.update();
        client.update();
    }

    // Find the conn id on the client side. After the loopback connect, the
    // client tracks a single connection.
    let conns = client.world.resource::<NetSession>().connections();
    let conn = conns.first().copied().expect("client has connection");

    for n in 0..1000u32 {
        ping_tx.send(conn, Numbered { n }).expect("send");
    }

    // Pump until we've drained 1000 messages on the server side.
    let mut seen: Vec<u32> = Vec::new();
    for _ in 0..200 {
        server.update();
        client.update();
        if let Some(inbox) = server.world.get_resource::<NetInbox<Numbered>>() {
            for (_, _, message) in inbox.drain() {
                seen.push(message.n);
            }
        }
        if seen.len() >= 1000 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(seen.len(), 1000, "expected 1000 messages, got {}", seen.len());
    for (i, n) in seen.iter().enumerate() {
        assert_eq!(*n, i as u32, "out-of-order at idx {i}: got {n}");
    }
}

#[test]
fn net_stats_count_send_receive_and_routing() {
    let fabric = LoopbackFabric::new();

    let mut server = App::new();
    let server_plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(41),
        })
        .same_thread();
    server_plugin.recv::<Numbered>(ChannelKind::ReliableOrdered);
    server.add_plugin(server_plugin);
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(41), None)
        .expect("start server");

    let mut client = App::new();
    let client_plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(42),
        })
        .same_thread();
    let tx_handle = client_plugin.send::<Numbered>(ChannelKind::ReliableOrdered);
    client.add_plugin(client_plugin);
    let tx = tx_handle.get();

    server.run_once();
    client.run_once();
    client.world.resource::<NetSession>().connect(addr(41)).unwrap();
    for _ in 0..50 {
        server.update();
        client.update();
    }
    let conn = client.world.resource::<NetSession>().connections()[0];
    tx.send(conn, Numbered { n: 7 }).unwrap();

    for _ in 0..50 {
        server.update();
        client.update();
        if server
            .world
            .get_resource::<NetInbox<Numbered>>()
            .map(|inbox| inbox.len() == 1)
            .unwrap_or(false)
        {
            break;
        }
    }

    let received = server
        .world
        .resource::<NetInbox<Numbered>>()
        .drain()
        .into_iter()
        .map(|(_, _, message)| message.n)
        .collect::<Vec<_>>();
    assert_eq!(received, vec![7]);

    let client_stats = client.world.resource::<NetSession>().stats();
    assert_eq!(client_stats.connect_commands, 1);
    assert_eq!(client_stats.send_commands, 1);
    assert_eq!(client_stats.frames_sent, 1);
    assert!(client_stats.bytes_sent > 0);

    let server_stats = server.world.resource::<NetSession>().stats();
    assert_eq!(server_stats.connections_opened, 1);
    assert_eq!(server_stats.transport_payloads_received, 1);
    assert_eq!(server_stats.frames_received, 1);
    assert_eq!(server_stats.typed_messages_routed, 1);
    assert!(server_stats.bytes_received > 0);
}

#[test]
fn net_stats_count_fault_dropped_send_as_sent_not_received() {
    let fabric = LoopbackFabric::new();

    let mut server = App::new();
    let server_plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(43),
        })
        .same_thread();
    server_plugin.recv::<Numbered>(ChannelKind::ReliableOrdered);
    server.add_plugin(server_plugin);
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(43), None)
        .expect("start server");

    let mut client = App::new();
    let client_plugin = NetPlugin::new()
        .transport(acacia_net::engine::faulty_loopback_transport(
            fabric.clone(),
            addr(44),
            LoopbackFaults::drop_every(1),
        ))
        .same_thread();
    let tx_handle = client_plugin.send::<Numbered>(ChannelKind::ReliableOrdered);
    client.add_plugin(client_plugin);
    let tx = tx_handle.get();

    server.run_once();
    client.run_once();
    client.world.resource::<NetSession>().connect(addr(43)).unwrap();
    for _ in 0..50 {
        server.update();
        client.update();
    }
    let conn = client.world.resource::<NetSession>().connections()[0];
    tx.send(conn, Numbered { n: 99 }).unwrap();

    for _ in 0..20 {
        server.update();
        client.update();
    }

    assert!(server.world.resource::<NetInbox<Numbered>>().is_empty());
    let client_stats = client.world.resource::<NetSession>().stats();
    assert_eq!(client_stats.send_commands, 1);
    assert_eq!(client_stats.frames_sent, 1);
    let server_stats = server.world.resource::<NetSession>().stats();
    assert_eq!(server_stats.frames_received, 0);
}

// ---------------------------------------------------------------------------
// Backpressure: when the engine -> network-thread command queue fills, the
// next `Sender::send` returns `NetError::Backpressure`.
// ---------------------------------------------------------------------------

#[test]
fn backpressure_returned_when_queue_full() {
    // Use `same_thread` mode so the driver does NOT drain commands
    // automatically; we control pumping. Fill the queue by issuing more
    // sends than the queue depth and observe the variant on the
    // overflowing send.

    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(300),
        })
        .same_thread();
    let tx_handle = plugin.send::<SnapMsg>(ChannelKind::ReliableOrdered);
    app.add_plugin(plugin);
    app.run_once();

    // Spin up a peer endpoint so the connect succeeds.
    let _peer = fabric.endpoint(addr(301));

    let net = app.world.resource::<NetSession>();
    let _conn = net.connect(addr(301)).unwrap();

    // Don't pump the driver; the bounded queue is 4096. Send 5000 times.
    let tx = tx_handle.get();
    let fake_conn = connection_id(1);

    let mut backpressure_count = 0usize;
    let mut success_count = 0usize;
    for _ in 0..5000 {
        match tx.send(fake_conn, SnapMsg { value: 7 }) {
            Ok(()) => success_count += 1,
            Err(NetError::Backpressure) => backpressure_count += 1,
            Err(e) => panic!("unexpected: {e}"),
        }
    }
    assert!(
        backpressure_count > 0,
        "expected at least one NetError::Backpressure, got {success_count} successes and 0 backpressure"
    );
    assert_eq!(
        app.world.resource::<NetSession>().stats().command_backpressure,
        backpressure_count as u64
    );
}

// ---------------------------------------------------------------------------
// Unknown MessageTypeId: logged + dropped, not fatal.
// ---------------------------------------------------------------------------

#[test]
fn unknown_type_id_does_not_panic_or_disconnect() {
    let fabric = LoopbackFabric::new();

    // Server registers SnapMsg (NOT UnknownMsg).
    let mut server = App::new();
    let s_plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(101),
        })
        .same_thread();
    s_plugin.recv::<SnapMsg>(ChannelKind::ReliableOrdered);
    server.add_plugin(s_plugin);
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(101), None)
        .expect("start server");

    // Client sends UnknownMsg using a fresh sender. We open it via the NetSession
    // resource after build.
    let mut client = App::new();
    let c_plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(102),
        })
        .same_thread();
    client.add_plugin(c_plugin);

    server.run_once();
    client.run_once();

    let tx = client
        .world
        .resource::<NetSession>()
        .open_sender::<UnknownMsg>(ChannelKind::ReliableOrdered)
        .unwrap();
    let _ = client.world.resource::<NetSession>().connect(addr(101)).unwrap();

    for _ in 0..50 {
        server.update();
        client.update();
    }
    let conn = client.world.resource::<NetSession>().connections()[0];
    tx.send(conn, UnknownMsg { junk: 0xDEADBEEF }).unwrap();

    for _ in 0..50 {
        server.update();
        client.update();
    }

    // The server's connection list is still valid: an unknown type does
    // not cause a disconnect.
    assert_eq!(server.world.resource::<NetSession>().connections().len(), 1);
    assert_eq!(server.world.resource::<NetSession>().stats().unknown_message_ids, 1);
}

/// A payload that does not decode is counted and dropped, and the messages after it still arrive.
#[test]
fn a_malformed_typed_message_is_counted_and_its_sender_stays_connected() {
    let fabric = LoopbackFabric::new();
    let plugin = |port| {
        NetPlugin::new()
            .transport(TransportChoice::Loopback {
                fabric: fabric.clone(),
                local: addr(port),
            })
            .same_thread()
    };
    let (mut server, _reply) = peer(plugin(103), LaunchValues::default());
    let (mut client, send) = peer(plugin(104), LaunchValues::default());
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(103), None)
        .unwrap();
    client.world.resource::<NetSession>().connect(addr(103)).unwrap();
    let conn = drive(&mut server, &mut client, |_, client| {
        client.world.resource::<NetSession>().connections().first().copied()
    });

    send_raw(
        &client.world.resource::<NetSession>(),
        conn,
        <Numbered as NetMessageEngine>::type_id(),
        ChannelKind::ReliableOrdered,
        &[0xff],
    )
    .unwrap();
    send.send(conn, Numbered { n: 5 }).unwrap();

    let (_, number) = drive(&mut server, &mut client, |server, _| received(server));
    assert_eq!(number, 5);
    let session = server.world.resource::<NetSession>();
    assert_eq!(session.stats().typed_decode_errors, 1);
    assert_eq!(session.stats().typed_messages_routed, 1);
    assert_eq!(session.connections().len(), 1);
}

// ---------------------------------------------------------------------------
// Conflict: declaring the same T with two different kinds returns NetError::Conflict.
// ---------------------------------------------------------------------------

#[test]
fn double_open_conflict_returns_conflict() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric,
            local: addr(200),
        })
        .same_thread();
    plugin.send::<ConflictMsg>(ChannelKind::ReliableOrdered);
    app.add_plugin(plugin);
    app.run_once();

    let net = app.world.resource::<NetSession>();
    let e = net.open_recv::<ConflictMsg>(ChannelKind::Unreliable);
    assert!(matches!(e, Err(NetError::Conflict)));
}

#[test]
#[should_panic(expected = "network registration conflict")]
fn duplicate_plugin_receivers_conflict_on_the_same_channel() {
    let mut app = App::new();
    let plugin = NetPlugin::new().same_thread();
    plugin.recv::<Numbered>(ChannelKind::ReliableOrdered);
    plugin.recv::<Numbered>(ChannelKind::ReliableOrdered);
    app.add_plugin(plugin);
}

#[test]
fn late_open_receiver_delivers_messages_without_an_ecs_inbox_resource() {
    let fabric = LoopbackFabric::new();
    let mut server = App::new();
    let mut client = App::new();
    for (app, local) in [(&mut server, addr(211)), (&mut client, addr(212))] {
        app.add_plugin(
            NetPlugin::new()
                .transport(TransportChoice::Loopback {
                    fabric: fabric.clone(),
                    local,
                })
                .same_thread(),
        );
        app.run_once();
    }
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(211), None)
        .unwrap();
    client.world.resource::<NetSession>().connect(addr(211)).unwrap();
    for _ in 0..50 {
        server.update();
        client.update();
    }
    let receiver = server
        .world
        .resource::<NetSession>()
        .open_recv::<Numbered>(ChannelKind::ReliableOrdered)
        .unwrap();
    assert!(matches!(
        server
            .world
            .resource::<NetSession>()
            .open_recv::<Numbered>(ChannelKind::ReliableOrdered),
        Err(NetError::Conflict)
    ));
    let sender = client
        .world
        .resource::<NetSession>()
        .open_sender::<Numbered>(ChannelKind::ReliableOrdered)
        .unwrap();
    let connection = client.world.resource::<NetSession>().connections()[0];
    sender.send(connection, Numbered { n: 42 }).unwrap();
    for _ in 0..50 {
        server.update();
        client.update();
    }
    assert!(server.world.get_resource::<NetInbox<Numbered>>().is_none());
    let messages = receiver.drain();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].2.n, 42);
    assert_eq!(messages[0].1, ChannelKind::ReliableOrdered);
    assert!(receiver.is_empty());
    assert_eq!(server.world.resource::<NetSession>().stats().unknown_message_ids, 0);
}

// ---------------------------------------------------------------------------
// `NetSession::cancel_connect` aborts an in-flight `connect()`.
//
// A reconnect loop (one `NetSession::connect` per second while
// disconnected) would otherwise leave parallel pending dials. When the peer
// came back, all of them would succeed and the consumer would get N copies
// of every broadcast message. Cancellation lets a re-dial supersede the
// previous attempt before the transport completes.
//
// This test issues 100 sequential `connect()` calls to a
// loopback fabric, cancels each one before the next, and asserts that at
// most one connection ever becomes live on the server.
// ---------------------------------------------------------------------------

#[test]
fn cancel_connect_supersedes_pending_dials() {
    let fabric = LoopbackFabric::new();

    // Server.
    let mut server = App::new();
    let server_plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(300),
        })
        .same_thread();
    server.add_plugin(server_plugin);
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(300), None)
        .expect("start server");
    server.run_once();

    // Client.
    let mut client = App::new();
    let client_plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(301),
        })
        .same_thread();
    client.add_plugin(client_plugin);
    client.run_once();

    // Issue 100 parallel `connect`s, cancelling each before the next.
    let mut last: Option<acacia_net::ConnectionId> = None;
    for _ in 0..100 {
        if let Some(c) = last {
            let _ = client.world.resource::<NetSession>().cancel_connect(c);
        }
        let conn = client
            .world
            .resource::<NetSession>()
            .connect(addr(300))
            .expect("connect");
        last = Some(conn);
    }

    // Pump enough cycles for the loopback fabric to complete the final
    // dial. We expect the server to observe exactly 1 active connection
    // (the un-cancelled final one).
    for _ in 0..200 {
        server.update();
        client.update();
        std::thread::sleep(Duration::from_millis(1));
    }

    let live = server.world.resource::<NetSession>().connections().len();
    assert!(
        live <= 1,
        "server should see at most 1 live connection after cancelled reconnect storm; saw {live}"
    );
}
