//! Editor binary.
//!
//! Listens on `127.0.0.1:7878`, reads CLI commands from stdin, and
//! broadcasts the corresponding [`NetMessage`] to every connected game.
//!
//! Commands:
//!   move   <id> <x> <y> <z>
//!   spawn  <id> <prefab>
//!   delete <id>
//!   set    <id> <key> <value-json>
//!   quit
//!
//! Channel: all messages ride `ReliableOrdered` (see `lib.rs` rationale).
//!
//! Runtime model: stdin reads happen on a side thread that pipes parsed
//! commands into a `flume` queue; the main thread drives `app.update()` on
//! a fixed-ish tick and drains the queue every tick.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_net::{
    core::plugin::TransportChoice, ChannelKind, NetEvent, NetPlugin, Sender,
};

use editor_livesync::{DeleteEntity, EntityId, MoveEntity, SetProperty, SpawnEntity, Vec3};

const LISTEN_ADDR: &str = "127.0.0.1:7878";
const TICK: Duration = Duration::from_millis(16);

/// Parsed CLI command. One per stdin line; malformed lines log a warning
/// and are dropped.
enum Cmd {
    Move(MoveEntity),
    Spawn(SpawnEntity),
    Delete(DeleteEntity),
    Set(SetProperty),
    Quit,
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let listen: SocketAddr = LISTEN_ADDR.parse().expect("listen addr parse");
    println!("editor: listening on {listen}");
    println!("editor: commands -- 'move <id> <x> <y> <z>', 'spawn <id> <prefab>',");
    println!("                    'delete <id>', 'set <id> <key> <value-json>', 'quit'");

    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::QuicListen(listen))
        .same_thread();

    // Declare four outbound message types. All ReliableOrdered.
    let move_tx = plugin.send::<MoveEntity>(ChannelKind::ReliableOrdered);
    let spawn_tx = plugin.send::<SpawnEntity>(ChannelKind::ReliableOrdered);
    let delete_tx = plugin.send::<DeleteEntity>(ChannelKind::ReliableOrdered);
    let set_tx = plugin.send::<SetProperty>(ChannelKind::ReliableOrdered);

    app.add_plugin(plugin);
    app.run_once();

    // After add_plugin / run_once the senders are populated. Resolve to
    // concrete `Sender<T>`.
    let move_tx: Sender<MoveEntity> = move_tx.get();
    let spawn_tx: Sender<SpawnEntity> = spawn_tx.get();
    let delete_tx: Sender<DeleteEntity> = delete_tx.get();
    let set_tx: Sender<SetProperty> = set_tx.get();

    // Stdin -> command channel.
    let (cmd_tx, cmd_rx) = flume::unbounded::<Cmd>();
    let quit_flag = Arc::new(AtomicBool::new(false));
    let stdin_quit = quit_flag.clone();
    thread::spawn(move || stdin_reader(cmd_tx, stdin_quit));

    let mut connected_clients: usize = 0;

    while !quit_flag.load(Ordering::Relaxed) {
        let frame_start = Instant::now();

        // Drive the network: net_drain in EarlyUpdate fills inboxes /
        // emits NetEvent; net_flush in LateUpdate pushes outbound bytes.
        app.update();

        // Surface connection lifecycle so the operator knows when a game
        // attaches / detaches. Important for the "disconnect handling"
        // verification step in the report.
        if let Some(events) = app.world.read_events::<NetEvent>() {
            for ev in events {
                match ev {
                    NetEvent::Connected { conn, addr } => {
                        connected_clients += 1;
                        println!(
                            "editor: game connected ({:?} from {addr}); total={connected_clients}",
                            conn
                        );
                    }
                    NetEvent::Disconnected { conn, reason } => {
                        connected_clients = connected_clients.saturating_sub(1);
                        println!(
                            "editor: game disconnected ({:?} reason={:?}); total={connected_clients}",
                            conn, reason
                        );
                    }
                    NetEvent::Error { conn, error } => {
                        eprintln!("editor: net error conn={conn:?}: {error}");
                    }
                }
            }
        }

        // Drain CLI command queue. Use broadcast: every connected game
        // sees every edit. The core's `Sender<T>::broadcast` is the only
        // affordance for "send to everyone"; that's perfect for an editor
        // preview where N=1 typically.
        for cmd in cmd_rx.try_iter() {
            match cmd {
                Cmd::Move(m) => {
                    println!(
                        "editor: > move id={} -> ({:.2}, {:.2}, {:.2})",
                        m.id.0, m.position.x, m.position.y, m.position.z
                    );
                    if let Err(e) = move_tx.broadcast(m) {
                        eprintln!("editor: move broadcast failed: {e}");
                    }
                }
                Cmd::Spawn(s) => {
                    println!("editor: > spawn id={} prefab='{}'", s.id.0, s.prefab);
                    if let Err(e) = spawn_tx.broadcast(s) {
                        eprintln!("editor: spawn broadcast failed: {e}");
                    }
                }
                Cmd::Delete(d) => {
                    println!("editor: > delete id={}", d.id.0);
                    if let Err(e) = delete_tx.broadcast(d) {
                        eprintln!("editor: delete broadcast failed: {e}");
                    }
                }
                Cmd::Set(s) => {
                    println!(
                        "editor: > set id={} key='{}' value={}",
                        s.id.0, s.key, s.value_json
                    );
                    if let Err(e) = set_tx.broadcast(s) {
                        eprintln!("editor: set broadcast failed: {e}");
                    }
                }
                Cmd::Quit => {
                    println!("editor: quit requested");
                    quit_flag.store(true, Ordering::Relaxed);
                }
            }
        }

        // Cooperative tick rate.
        let elapsed = frame_start.elapsed();
        if elapsed < TICK {
            thread::sleep(TICK - elapsed);
        }
    }

    // Best-effort: pump one more frame so any pending Disconnected
    // events fire before we drop the App.
    app.update();
    println!("editor: shutting down");
}

/// Stdin reader thread. Parses one line at a time into a `Cmd` and pushes
/// onto the command channel. EOF -> emit `Quit`.
fn stdin_reader(tx: flume::Sender<Cmd>, quit_flag: Arc<AtomicBool>) {
    use std::io::BufRead;
    let stdin = std::io::stdin();
    let lock = stdin.lock();
    for line in lock.lines() {
        if quit_flag.load(Ordering::Relaxed) {
            return;
        }
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                eprintln!("editor: stdin error: {e}");
                let _ = tx.send(Cmd::Quit);
                return;
            }
        };
        match parse_line(&line) {
            Ok(Some(cmd)) => {
                if tx.send(cmd).is_err() {
                    return;
                }
            }
            Ok(None) => {}
            Err(msg) => eprintln!("editor: bad command: {msg}"),
        }
    }
    let _ = tx.send(Cmd::Quit);
}

/// Parse one stdin line. Returns:
/// - `Ok(Some(cmd))` for a recognised command.
/// - `Ok(None)`      for an empty / whitespace-only line.
/// - `Err(msg)`      for a malformed command.
fn parse_line(line: &str) -> Result<Option<Cmd>, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let mut parts = trimmed.split_whitespace();
    let verb = parts.next().ok_or_else(|| "empty command".to_string())?;
    match verb {
        "quit" | "exit" => Ok(Some(Cmd::Quit)),
        "move" => {
            let id = parse_id(parts.next(), "move id")?;
            let x = parse_f32(parts.next(), "move x")?;
            let y = parse_f32(parts.next(), "move y")?;
            let z = parse_f32(parts.next(), "move z")?;
            Ok(Some(Cmd::Move(MoveEntity {
                id,
                position: Vec3::new(x, y, z),
            })))
        }
        "spawn" => {
            let id = parse_id(parts.next(), "spawn id")?;
            let prefab = parts.next().ok_or_else(|| "missing prefab".to_string())?;
            Ok(Some(Cmd::Spawn(SpawnEntity {
                id,
                prefab: prefab.to_string(),
            })))
        }
        "delete" => {
            let id = parse_id(parts.next(), "delete id")?;
            Ok(Some(Cmd::Delete(DeleteEntity { id })))
        }
        "set" => {
            let id = parse_id(parts.next(), "set id")?;
            let key = parts
                .next()
                .ok_or_else(|| "missing key".to_string())?
                .to_string();
            // The rest of the line is the JSON value (so it can contain
            // whitespace). Find the offset of `key` in the original
            // trimmed line and take everything after the next whitespace.
            let rest_start = trimmed
                .find(&key)
                .map(|i| i + key.len())
                .unwrap_or(trimmed.len());
            let value_json = trimmed[rest_start..].trim().to_string();
            if value_json.is_empty() {
                return Err("missing JSON value".to_string());
            }
            Ok(Some(Cmd::Set(SetProperty {
                id,
                key,
                value_json,
            })))
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

fn parse_id(s: Option<&str>, what: &str) -> Result<EntityId, String> {
    let s = s.ok_or_else(|| format!("missing {what}"))?;
    let v: u64 = s.parse().map_err(|e| format!("{what}: {e}"))?;
    Ok(EntityId(v))
}

fn parse_f32(s: Option<&str>, what: &str) -> Result<f32, String> {
    let s = s.ok_or_else(|| format!("missing {what}"))?;
    s.parse().map_err(|e| format!("{what}: {e}"))
}
