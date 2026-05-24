//! Game binary.
//!
//! Connects to `127.0.0.1:7878`, applies incoming editor edits to an
//! in-memory `HashMap<EntityId, EntityState>`. Logs every applied delta.
//!
//! On disconnect: clean shutdown (NOT a panic). On periodic intervals
//! prints a one-line world summary so the operator can see the scene
//! evolve.
//!
//! Reconnect: if the editor goes away and comes back, the game retries
//! `Net::connect` every second until it succeeds.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_net::{
    core::plugin::TransportChoice, ChannelKind, ConnectionId, Net, NetEvent, NetInbox, NetPlugin,
};

use editor_livesync::{
    DeleteEntity, EntityId, EntityState, MoveEntity, SetProperty, SpawnEntity,
};

const SERVER_ADDR: &str = "127.0.0.1:7878";
const TICK: Duration = Duration::from_millis(16);
const SUMMARY_EVERY: Duration = Duration::from_secs(2);
const RECONNECT_DELAY: Duration = Duration::from_secs(1);

/// In-memory scene state. Built up purely by applying inbound edits; the
/// game never authors any of it locally.
#[derive(Default)]
struct GameWorld {
    entities: HashMap<EntityId, EntityState>,
    applied_deltas: u64,
}

impl GameWorld {
    fn apply_move(&mut self, m: MoveEntity) {
        let entry = self
            .entities
            .entry(m.id)
            .or_insert_with(|| EntityState::new("<implicit>"));
        entry.position = m.position;
        self.applied_deltas += 1;
        println!(
            "game:   applied move id={} -> ({:.2}, {:.2}, {:.2})",
            m.id.0, m.position.x, m.position.y, m.position.z
        );
    }

    fn apply_spawn(&mut self, s: SpawnEntity) {
        let prev = self.entities.insert(s.id, EntityState::new(s.prefab.clone()));
        self.applied_deltas += 1;
        if prev.is_some() {
            println!("game:   applied spawn id={} prefab='{}' (replaced)", s.id.0, s.prefab);
        } else {
            println!("game:   applied spawn id={} prefab='{}'", s.id.0, s.prefab);
        }
    }

    fn apply_delete(&mut self, d: DeleteEntity) {
        let existed = self.entities.remove(&d.id).is_some();
        self.applied_deltas += 1;
        if existed {
            println!("game:   applied delete id={}", d.id.0);
        } else {
            println!("game:   applied delete id={} (no-op, not in world)", d.id.0);
        }
    }

    fn apply_set(&mut self, s: SetProperty) {
        let entry = self
            .entities
            .entry(s.id)
            .or_insert_with(|| EntityState::new("<implicit>"));
        entry.properties.insert(s.key.clone(), s.value_json.clone());
        self.applied_deltas += 1;
        println!(
            "game:   applied set id={} key='{}' value={}",
            s.id.0, s.key, s.value_json
        );
    }

    fn summary(&self) -> String {
        let n = self.entities.len();
        if n == 0 {
            return format!("(empty world, {} deltas applied)", self.applied_deltas);
        }
        let mut ids: Vec<&EntityId> = self.entities.keys().collect();
        ids.sort_by_key(|e| e.0);
        let head: Vec<String> = ids
            .iter()
            .take(5)
            .map(|id| {
                let e = &self.entities[id];
                format!(
                    "{}:{}@({:.1},{:.1},{:.1})",
                    id.0, e.prefab, e.position.x, e.position.y, e.position.z
                )
            })
            .collect();
        let tail = if n > 5 { format!(" ... +{} more", n - 5) } else { String::new() };
        format!(
            "{n} entities, {} deltas; {}{}",
            self.applied_deltas,
            head.join(", "),
            tail
        )
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let server: SocketAddr = SERVER_ADDR.parse().expect("server addr parse");
    println!("game: dialing {server}");

    let mut app = App::new();
    // W9 S-C1: editor-livesync dials a peer that ships a self-signed cert
    // (the editor binary). Use the insecure verifier path explicitly; the
    // sample's Cargo.toml opts in to the `insecure-skip-verify` feature.
    let plugin = NetPlugin::new()
        .transport(TransportChoice::QuicClientInsecure)
        .same_thread();

    // Declare four inbound message types.
    plugin.recv::<MoveEntity>(ChannelKind::ReliableOrdered);
    plugin.recv::<SpawnEntity>(ChannelKind::ReliableOrdered);
    plugin.recv::<DeleteEntity>(ChannelKind::ReliableOrdered);
    plugin.recv::<SetProperty>(ChannelKind::ReliableOrdered);

    app.add_plugin(plugin);
    app.run_once();

    // Initial connect attempt. Failures here surface as NetEvent::Error
    // /  Disconnected once we start ticking.
    let mut initial_dial = initiate_connect(&mut app, server);

    // SIGINT -> graceful shutdown. We're a single-binary demo so a flag
    // is enough; no signal handling crate needed.
    let quit = Arc::new(AtomicBool::new(false));
    install_ctrlc(quit.clone());

    let mut world = GameWorld::default();
    let mut connected_to: Option<ConnectionId> = None;
    // W9 C-B3: track the last-issued dial so we can cancel it before
    // re-dialling on retry. Even though `Net::connect` is now idempotent
    // (returns the same id while a dial is in flight), once a connection
    // becomes terminal (Disconnected/Error) the dedup entry is cleared
    // and a fresh `connect` issues a new dial. Explicitly cancelling on
    // retry is the engine-recommended pattern.
    let mut last_dial: Option<ConnectionId> = initial_dial.take();
    let mut last_summary = Instant::now();
    let mut last_reconnect_attempt = Instant::now();

    while !quit.load(Ordering::Relaxed) {
        let frame_start = Instant::now();
        app.update();

        // 1. Handle lifecycle events.
        if let Some(events) = app.world.read_events::<NetEvent>() {
            for ev in events {
                match ev {
                    NetEvent::Connected { conn, addr } => {
                        println!("game: connected to {addr} as {conn:?}");
                        connected_to = Some(*conn);
                    }
                    NetEvent::Disconnected { conn, reason } => {
                        println!(
                            "game: disconnected from {conn:?} (reason={:?}); will retry",
                            reason
                        );
                        connected_to = None;
                        // W9 C-B3: drop the dial-id we were tracking so
                        // the reconnect path issues a fresh `connect`.
                        last_dial = None;
                        last_reconnect_attempt = Instant::now();
                    }
                    NetEvent::Error { conn, error } => {
                        // Initial dial-failed surfaces here; not fatal.
                        eprintln!("game: net error conn={conn:?}: {error}");
                    }
                }
            }
        }

        // 2. Drain each inbound type and apply. The core's `NetInbox<T>`
        //    is single-consumer-per-type by design, so one drain site per
        //    type is correct.
        drain_and_apply(&app, &mut world);

        // 3. Periodic world summary (proves the world is evolving even
        //    when no individual edit is visible right now).
        if last_summary.elapsed() >= SUMMARY_EVERY {
            println!("game: world summary -- {}", world.summary());
            last_summary = Instant::now();
        }

        // 4. Reconnect logic. If we lost the connection, try once per
        //    second to reconnect.
        //
        //    W9 C-B3: cancel the previous dial before re-issuing. Even
        //    though `Net::connect` dedups by `addr` while in flight, the
        //    explicit `cancel_connect` makes intent clear and is required
        //    once the previous attempt has terminated but the user wants
        //    to abandon any partially-completed handshake.
        if connected_to.is_none()
            && last_reconnect_attempt.elapsed() >= RECONNECT_DELAY
        {
            if let Some(prev) = last_dial.take() {
                let _ = app.world.resource::<Net>().cancel_connect(prev);
            }
            println!("game: attempting reconnect to {server}");
            last_dial = initiate_connect(&mut app, server);
            last_reconnect_attempt = Instant::now();
        }

        let elapsed = frame_start.elapsed();
        if elapsed < TICK {
            thread::sleep(TICK - elapsed);
        }
    }

    println!("game: shutting down -- final state: {}", world.summary());
}

fn initiate_connect(app: &mut App, addr: SocketAddr) -> Option<ConnectionId> {
    let net = app.world.resource::<Net>();
    match net.connect(addr) {
        Ok(conn) => {
            println!("game: dialed {addr} as {conn:?} (handshake pending)");
            Some(conn)
        }
        Err(e) => {
            eprintln!("game: connect failed: {e}");
            None
        }
    }
}

fn drain_and_apply(app: &App, world: &mut GameWorld) {
    // Move
    if let Some(inbox) = app.world.get_resource::<NetInbox<MoveEntity>>() {
        for incoming in inbox.drain() {
            world.apply_move(incoming.message);
        }
    }
    // Spawn
    if let Some(inbox) = app.world.get_resource::<NetInbox<SpawnEntity>>() {
        for incoming in inbox.drain() {
            world.apply_spawn(incoming.message);
        }
    }
    // Delete
    if let Some(inbox) = app.world.get_resource::<NetInbox<DeleteEntity>>() {
        for incoming in inbox.drain() {
            world.apply_delete(incoming.message);
        }
    }
    // Set
    if let Some(inbox) = app.world.get_resource::<NetInbox<SetProperty>>() {
        for incoming in inbox.drain() {
            world.apply_set(incoming.message);
        }
    }
    // `Res<NetInbox<T>>` would be the more idiomatic accessor inside a
    // registered system, but this binary drives `App::update()` from an
    // external loop and reaches into `world` directly. See REPORT.md
    // "API gaps for non-game use".
}

#[cfg(unix)]
fn install_ctrlc(flag: Arc<AtomicBool>) {
    // Minimal: not pulling in ctrlc crate. We rely on the user closing
    // stdin / killing the process. The flag stays false; the loop exits
    // when the process is killed.
    let _ = flag;
}

#[cfg(not(unix))]
fn install_ctrlc(_flag: Arc<AtomicBool>) {}
