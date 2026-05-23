//! Ping/Pong end-to-end smoke test over real QUIC.
//!
//! Two `App` instances in one process. The server accepts a connection
//! from the client, the client sends 10 `Ping`s on a ReliableOrdered
//! channel, the server replies with one `Pong` per `Ping`. The process
//! exits 0 when 10 round-trips have completed.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_ecs::Phase;
use acacia_net::{
    core::plugin::TransportChoice, ChannelKind, NetEvent, NetInbox, NetMessage, NetPlugin,
};
use serde::{Deserialize, Serialize};

#[derive(NetMessage, Serialize, Deserialize, Debug, Clone)]
struct Ping {
    seq: u32,
}

#[derive(NetMessage, Serialize, Deserialize, Debug, Clone)]
struct Pong {
    seq: u32,
}

fn server_app(addr: SocketAddr) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::QuicListen(addr))
        .same_thread();
    let pong_tx_handle = plugin.send::<Pong>(ChannelKind::ReliableOrdered);
    plugin.recv::<Ping>(ChannelKind::ReliableOrdered);
    app.add_plugin(plugin);

    let pong_tx = pong_tx_handle.get();
    app.add_system(
        Phase::Update,
        move |inbox: acacia_ecs::Res<NetInbox<Ping>>| {
            for ping in inbox.drain() {
                let _ = pong_tx.send(
                    ping.from,
                    Pong {
                        seq: ping.message.seq,
                    },
                );
            }
        },
    );

    // Tickle the schedule to install it.
    app.run_once();
    app
}

fn client_app(server: SocketAddr) -> (App, acacia_net::Sender<Ping>) {
    let mut app = App::new();
    // W9 S-C1: the smoke server uses a generated self-signed cert; use the
    // insecure verifier path explicitly (gated behind the
    // `insecure-skip-verify` feature) rather than the default WebPKI roots
    // verifier.
    let plugin = NetPlugin::new()
        .transport(TransportChoice::QuicClientInsecure)
        .same_thread();
    let ping_tx_handle = plugin.send::<Ping>(ChannelKind::ReliableOrdered);
    plugin.recv::<Pong>(ChannelKind::ReliableOrdered);
    app.add_plugin(plugin);

    let ping_tx = ping_tx_handle.get();
    app.run_once();

    let _conn = {
        let net = app.world.resource::<acacia_net::Net>();
        net.connect(server).expect("client connect")
    };

    (app, ping_tx)
}

fn main() {
    tracing_subscriber::fmt::try_init().ok();

    let server_addr: SocketAddr = "127.0.0.1:34567".parse().unwrap();

    let mut server = server_app(server_addr);
    println!("server listening on {server_addr}");

    let (mut client, ping_tx) = client_app(server_addr);
    println!("client dialed {server_addr}");

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut conn_id: Option<acacia_net::ConnectionId> = None;

    // Step 1: drive both apps until Connected.
    while Instant::now() < deadline {
        server.update();
        client.update();
        if let Some(events) = client.world.read_events::<NetEvent>() {
            for ev in events {
                if let NetEvent::Connected { conn, .. } = ev {
                    conn_id = Some(*conn);
                    println!("client connected: {conn:?}");
                }
            }
        }
        if conn_id.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    let conn = conn_id.expect("client never observed Connected within 10s");

    // Step 2: send 10 Pings, count Pongs back.
    let mut pong_count = 0u32;
    let mut next_seq = 0u32;

    while pong_count < 10 && Instant::now() < deadline {
        if next_seq < 10 {
            ping_tx
                .send(conn, Ping { seq: next_seq })
                .expect("ping send");
            next_seq += 1;
        }

        server.update();
        client.update();

        let pong_inbox = client.world.get_resource::<NetInbox<Pong>>().unwrap();
        let drained = pong_inbox.drain();
        for p in drained {
            println!("pong {} from {:?}", p.message.seq, p.from);
            pong_count += 1;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    if pong_count >= 10 {
        println!("OK: {pong_count} pongs received");
        std::process::exit(0);
    } else {
        eprintln!("FAIL: only {pong_count}/10 pongs received before deadline");
        std::process::exit(1);
    }
}
