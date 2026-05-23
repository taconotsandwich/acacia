//! W8 dogfood stress harness for `acacia-net`.
//!
//! One binary, three modes:
//!
//! - `--mode server`: open a QUIC listener, replicate K entities with a
//!   `WorkloadState` component, mutate each one every tick, record per-
//!   tick budget, CPU/RAM, throughput.
//! - `--mode client`: connect to the server, receive replicated state,
//!   send periodic `Ping` probes to measure RTT, record connection time
//!   and missed-snapshot counts. Optionally send `InputProbe` at a
//!   configurable rate.
//! - `--mode harness`: spawn one server child, N client children, wait
//!   for the configured duration, collect each child's JSON summary
//!   from stdout, and tabulate to stdout + write CSVs under
//!   `results/`. The harness never speaks the network protocol itself.
//!
//! Fault injection is *not* done inside the process. The `acacia-net`
//! transport choice does not expose a hook for a trait-wrapped transport,
//! and the spec explicitly accepts `tc netem` as the documented mechanism
//! (see the design notes). The harness reads
//! `--condition pristine|typical|harsh` only to label the output; the
//! operator is responsible for setting up `tc netem` on `lo` beforehand
//! (see `README.md`).

#![allow(clippy::too_many_arguments)]

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{Component, Phase};
use acacia_net::core::plugin::TransportChoice;
use acacia_net::replication::ReplicationPlugin;
use acacia_net::{ChannelKind, Net, NetEvent, NetInbox, NetMessage, NetPlugin, Replicated};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Wire types
// ---------------------------------------------------------------------------

/// The replicated workload component. Server mutates `vel_*` each tick so
/// per-component deltas always have something to ship; `pos_*` integrates.
#[derive(Debug, Clone, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct WorkloadState {
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    vel_x: f32,
    vel_y: f32,
    vel_z: f32,
    /// Periodically-stamped tick counter so clients can detect missed snapshots.
    server_tick: u32,
}

/// Latency probe. Client -> server with a send timestamp (client clock,
/// nanos since UNIX epoch). The server echoes a `PongProbe` carrying the
/// same `seq` and `t_sent`. The client uses its own clock to compute RTT.
#[derive(Debug, Clone, NetMessage, Serialize, Deserialize)]
struct PingProbe {
    seq: u32,
    /// Client's send time, nanos since UNIX epoch. Echoed unchanged.
    t_sent: u128,
}

#[derive(Debug, Clone, NetMessage, Serialize, Deserialize)]
struct PongProbe {
    seq: u32,
    t_sent: u128,
}

/// Optional input traffic from client -> server. The server doesn't act
/// on it; it just drains the inbox to keep symmetry with the
/// `prediction::InputEnvelope` traffic pattern the spec describes
/// (see the design notes §prediction).
#[derive(Debug, Clone, NetMessage, Serialize, Deserialize)]
struct InputProbe {
    seq: u32,
    move_x: f32,
    move_y: f32,
}

// ---------------------------------------------------------------------------
// Per-run summary written to stdout as a single JSON line on exit.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
enum Summary {
    Server(ServerSummary),
    Client(ClientSummary),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ServerSummary {
    tag: String,
    n_clients_configured: usize,
    k_entities: usize,
    ticks_run: u64,
    /// Sequence of per-tick `LateUpdate` budgets, microseconds.
    tick_budget_us_p50: u64,
    tick_budget_us_p95: u64,
    tick_budget_us_max: u64,
    /// Inter-tick spacing standard deviation (jitter), microseconds.
    tick_jitter_us_stddev: f64,
    /// Mean tick spacing, microseconds.
    tick_spacing_us_mean: f64,
    /// Pongs returned (proxy for ping load handled).
    pongs_sent: u64,
    pings_received: u64,
    /// Bytes-on-wire counter is not exposed by `acacia-net` today; we
    /// report what we can measure -- replication deltas observed via
    /// the ECS resource counter.
    replication_clock_ticks: u32,
    cpu_user_us: u64,
    cpu_sys_us: u64,
    rss_max_kb: u64,
    connections_seen: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClientSummary {
    tag: String,
    client_index: usize,
    k_entities: usize,
    /// Time from `Net::connect` to first `NetEvent::Connected`, microseconds.
    /// Zero if never connected.
    connect_time_us: u64,
    ticks_run: u64,
    pings_sent: u64,
    pongs_received: u64,
    /// RTT percentiles, microseconds. Zero if no pongs.
    rtt_us_p50: u64,
    rtt_us_p95: u64,
    rtt_us_max: u64,
    /// Replication snapshots delivered (number of distinct `server_tick`
    /// values seen on entity 0). A monotonic stream means "no skipped
    /// frames". `missed_snapshots` counts `server_tick[k+1] - server_tick[k]
    /// > expected_step`. Both are approximate -- replication is at the tick
    /// rate, not at the wire rate.
    distinct_server_ticks_seen: u64,
    missed_snapshots: u64,
    last_server_tick: u32,
    cpu_user_us: u64,
    cpu_sys_us: u64,
    rss_max_kb: u64,
}

// ---------------------------------------------------------------------------
// CLI parsing (hand-rolled; the binary should not pull clap for one
// command). Flags are positional `--key value`; unknown flags are an error.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Cli {
    mode: Mode,
    /// Server address. Server binds it; clients dial it.
    server_addr: SocketAddr,
    /// Number of clients (harness mode only).
    n_clients: usize,
    /// Replicated entities (server / per-client expected count).
    k_entities: usize,
    /// Server tick rate (Hz).
    tick_hz: u32,
    /// Client ping rate (Hz).
    ping_hz: u32,
    /// Client input rate (Hz). Zero = no input traffic.
    input_hz: u32,
    /// Run duration, seconds. Harness uses this for all children.
    duration_s: u64,
    /// Label applied to outputs ("pristine", "typical", "harsh", etc.).
    condition: String,
    /// Path to write CSV (server/client modes); the harness picks a path.
    csv: Option<String>,
    /// Client index. Used by client mode to identify itself in logs.
    client_index: usize,
    /// Path to the `net-stress` binary (harness only). Defaults to current
    /// exe.
    bin: Option<String>,
    /// Directory for harness output. Defaults to `./results`.
    out_dir: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Server,
    Client,
    Harness,
}

impl Cli {
    fn parse() -> Result<Self, String> {
        let mut args = std::env::args().skip(1).collect::<Vec<_>>();

        // Default values.
        let mut mode: Option<Mode> = None;
        let mut server_addr: SocketAddr = "127.0.0.1:34567".parse().unwrap();
        let mut n_clients: usize = 8;
        let mut k_entities: usize = 200;
        let mut tick_hz: u32 = 30;
        let mut ping_hz: u32 = 10;
        let mut input_hz: u32 = 0;
        let mut duration_s: u64 = 15;
        let mut condition = "pristine".to_string();
        let mut csv: Option<String> = None;
        let mut client_index: usize = 0;
        let mut bin: Option<String> = None;
        let mut out_dir = "results".to_string();

        while !args.is_empty() {
            let flag = args.remove(0);
            let val = args.first().cloned();
            let consume = |val: Option<String>| -> Result<String, String> {
                val.ok_or_else(|| format!("flag {flag} expects a value"))
            };
            match flag.as_str() {
                "--mode" => {
                    let v = consume(val)?;
                    args.remove(0);
                    mode = Some(match v.as_str() {
                        "server" => Mode::Server,
                        "client" => Mode::Client,
                        "harness" => Mode::Harness,
                        other => return Err(format!("unknown mode {other}")),
                    });
                }
                "--addr" => {
                    let v = consume(val)?;
                    args.remove(0);
                    server_addr = v.parse().map_err(|e| format!("--addr parse: {e}"))?;
                }
                "--n" => {
                    let v = consume(val)?;
                    args.remove(0);
                    n_clients = v.parse().map_err(|e| format!("--n parse: {e}"))?;
                }
                "--k" => {
                    let v = consume(val)?;
                    args.remove(0);
                    k_entities = v.parse().map_err(|e| format!("--k parse: {e}"))?;
                }
                "--tick-hz" => {
                    let v = consume(val)?;
                    args.remove(0);
                    tick_hz = v.parse().map_err(|e| format!("--tick-hz parse: {e}"))?;
                }
                "--ping-hz" => {
                    let v = consume(val)?;
                    args.remove(0);
                    ping_hz = v.parse().map_err(|e| format!("--ping-hz parse: {e}"))?;
                }
                "--input-hz" => {
                    let v = consume(val)?;
                    args.remove(0);
                    input_hz = v.parse().map_err(|e| format!("--input-hz parse: {e}"))?;
                }
                "--duration" | "--duration-s" => {
                    let v = consume(val)?;
                    args.remove(0);
                    duration_s = v.parse().map_err(|e| format!("--duration parse: {e}"))?;
                }
                "--condition" => {
                    let v = consume(val)?;
                    args.remove(0);
                    condition = v;
                }
                "--csv" => {
                    let v = consume(val)?;
                    args.remove(0);
                    csv = Some(v);
                }
                "--client-index" => {
                    let v = consume(val)?;
                    args.remove(0);
                    client_index = v.parse().map_err(|e| format!("--client-index: {e}"))?;
                }
                "--bin" => {
                    let v = consume(val)?;
                    args.remove(0);
                    bin = Some(v);
                }
                "--out-dir" => {
                    let v = consume(val)?;
                    args.remove(0);
                    out_dir = v;
                }
                "--help" | "-h" => {
                    println!("{}", help_text());
                    std::process::exit(0);
                }
                other => return Err(format!("unknown flag {other}")),
            }
        }

        let mode = mode.ok_or_else(|| "--mode is required".to_string())?;
        Ok(Cli {
            mode,
            server_addr,
            n_clients,
            k_entities,
            tick_hz,
            ping_hz,
            input_hz,
            duration_s,
            condition,
            csv,
            client_index,
            bin,
            out_dir,
        })
    }
}

fn help_text() -> &'static str {
    "net-stress -- W8 stress harness for acacia-net

USAGE:
  net-stress --mode server   [--addr A] [--k K] [--tick-hz HZ] [--duration S] [--csv FILE] [--condition LABEL]
  net-stress --mode client   [--addr A] [--k K] [--ping-hz HZ] [--input-hz HZ] [--duration S] [--csv FILE] [--client-index I]
  net-stress --mode harness  [--addr A] [--n N] [--k K] [--tick-hz HZ] [--ping-hz HZ] [--duration S] [--condition L] [--out-dir D] [--bin PATH]

The harness spawns one server child and N client children, waits the
configured duration, and tabulates each child's JSON summary line.

Fault injection: see README.md (tc netem recipes for pristine/typical/harsh)."
}

// ---------------------------------------------------------------------------
// Linux /proc helpers. macOS / others get zero.
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Copy)]
struct ProcStats {
    cpu_user_us: u64,
    cpu_sys_us: u64,
    rss_kb: u64,
}

#[cfg(target_os = "linux")]
fn proc_stats() -> ProcStats {
    // /proc/self/stat fields (man 5 proc): utime (14), stime (15) in clock ticks.
    let stat = match std::fs::read_to_string("/proc/self/stat") {
        Ok(s) => s,
        Err(_) => return ProcStats::default(),
    };
    // Find ')' to skip past the (comm) field which may contain spaces.
    let rparen = stat.rfind(')').unwrap_or(0);
    let fields: Vec<&str> = stat[rparen + 1..].split_whitespace().collect();
    // After ')' there is one space then state (field 3) at index 0. So
    // utime is field 14, index 14 - 3 = 11; stime is field 15, index 12.
    let ticks_per_sec = clk_tck();
    let utime: u64 = fields.get(11).and_then(|s| s.parse().ok()).unwrap_or(0);
    let stime: u64 = fields.get(12).and_then(|s| s.parse().ok()).unwrap_or(0);
    let cpu_user_us = if ticks_per_sec > 0 {
        utime * 1_000_000 / ticks_per_sec
    } else {
        0
    };
    let cpu_sys_us = if ticks_per_sec > 0 {
        stime * 1_000_000 / ticks_per_sec
    } else {
        0
    };

    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rss_kb = status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    ProcStats {
        cpu_user_us,
        cpu_sys_us,
        rss_kb,
    }
}

#[cfg(target_os = "linux")]
fn clk_tck() -> u64 {
    // sysconf(_SC_CLK_TCK) -- typically 100 on Linux. Avoid linking libc.
    // The default is correct for every distro I'm aware of; if we're
    // wrong, only the CPU number is wrong (by a constant factor).
    100
}

#[cfg(not(target_os = "linux"))]
fn proc_stats() -> ProcStats {
    static WARNED: std::sync::Once = std::sync::Once::new();
    WARNED.call_once(|| {
        eprintln!("net-stress: /proc not available on this platform; CPU/RSS will be zero");
    });
    ProcStats::default()
}

// ---------------------------------------------------------------------------
// Tick clock
// ---------------------------------------------------------------------------

/// Helper for fixed-rate ticking with measurements. The tick deadline is
/// advanced by the configured period each pass; we measure the actual
/// inter-tick spacing for jitter analysis.
struct TickClock {
    period: Duration,
    next: Instant,
    last_tick_at: Option<Instant>,
}

impl TickClock {
    fn new(hz: u32) -> Self {
        let period = Duration::from_nanos(1_000_000_000 / hz.max(1) as u64);
        Self {
            period,
            next: Instant::now(),
            last_tick_at: None,
        }
    }

    /// Sleep until the next tick boundary. Returns the *actual* spacing
    /// between this tick and the previous one as measured at wake time
    /// (i.e. how much real wall time elapsed since the previous call to
    /// `wait`). This captures scheduler jitter, GC pauses, etc., rather
    /// than the configured nominal period.
    fn wait(&mut self) -> Duration {
        let now = Instant::now();
        if self.next > now {
            std::thread::sleep(self.next - now);
        }
        let actual = Instant::now();
        let spaced = if let Some(prev) = self.last_tick_at {
            actual.saturating_duration_since(prev)
        } else {
            self.period
        };
        self.last_tick_at = Some(actual);
        self.next += self.period;
        // If we fell behind by more than one period (slow tick), drop the
        // accumulated debt; otherwise we'd burst-spin to catch up.
        let lag = actual.saturating_duration_since(self.next);
        if lag > self.period {
            self.next = actual + self.period;
        }
        spaced
    }
}

// ---------------------------------------------------------------------------
// Percentile helpers
// ---------------------------------------------------------------------------

fn percentile_u64(samples: &mut [u64], p: f64) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    samples.sort_unstable();
    let idx = ((samples.len() as f64 - 1.0) * p).round() as usize;
    samples[idx.min(samples.len() - 1)]
}

fn stddev(samples: &[u64]) -> f64 {
    if samples.len() < 2 {
        return 0.0;
    }
    let mean = samples.iter().sum::<u64>() as f64 / samples.len() as f64;
    let var = samples
        .iter()
        .map(|&v| {
            let d = v as f64 - mean;
            d * d
        })
        .sum::<f64>()
        / (samples.len() - 1) as f64;
    var.sqrt()
}

fn mean(samples: &[u64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.iter().sum::<u64>() as f64 / samples.len() as f64
}

// ---------------------------------------------------------------------------
// Server mode
// ---------------------------------------------------------------------------

fn run_server(cli: &Cli) -> Result<(), String> {
    let tag = cli.condition.clone();
    let server_addr = cli.server_addr;
    let k = cli.k_entities;
    let tick_hz = cli.tick_hz;
    let duration = Duration::from_secs(cli.duration_s);

    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::QuicListen(server_addr))
        .same_thread();

    // Replication: server-side. We replicate one type -- WorkloadState --
    // to all connected clients.
    let rep = ReplicationPlugin::server(&plugin);
    rep.replicate::<WorkloadState>();

    // Ping/Pong probes -- the server receives Pings and replies Pongs.
    plugin.recv::<PingProbe>(ChannelKind::ReliableUnordered);
    let pong_handle = plugin.send::<PongProbe>(ChannelKind::ReliableUnordered);

    // Optional input drain.
    plugin.recv::<InputProbe>(ChannelKind::Unreliable);

    app.add_plugin(plugin);
    app.add_plugin(rep);

    // Init schedule before we touch the world (need resources installed).
    app.run_once();

    let pong_tx = pong_handle.get();

    // Shared counters so the harness can report ping load served. We
    // create them here so the per-frame closures can capture references
    // to the same atomics the main loop reads.
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;
    let pings_recv = Arc::new(AtomicU64::new(0));
    let pongs_sent = Arc::new(AtomicU64::new(0));

    {
        let pings_recv = pings_recv.clone();
        let pongs_sent = pongs_sent.clone();
        // Install a ping handler that runs in Update: drain inbox, send pongs.
        app.add_system(
            Phase::Update,
            move |inbox: acacia_ecs::Res<NetInbox<PingProbe>>| {
                for ping in inbox.drain() {
                    pings_recv.fetch_add(1, Ordering::Relaxed);
                    if pong_tx
                        .send(
                            ping.from,
                            PongProbe {
                                seq: ping.message.seq,
                                t_sent: ping.message.t_sent,
                            },
                        )
                        .is_ok()
                    {
                        pongs_sent.fetch_add(1, Ordering::Relaxed);
                    }
                }
            },
        );
    }

    // Install an input drain so the inbox doesn't grow without bound.
    app.add_system(
        Phase::Update,
        |inbox: acacia_ecs::Res<NetInbox<InputProbe>>| {
            for _ in inbox.drain() {}
        },
    );

    // Spawn K replicated entities.
    let mut entities: Vec<Entity> = Vec::with_capacity(k);
    for i in 0..k {
        let e = app.world.spawn();
        app.world.insert(
            e,
            WorkloadState {
                pos_x: i as f32,
                pos_y: 0.0,
                pos_z: 0.0,
                vel_x: 0.0,
                vel_y: 0.0,
                vel_z: 0.0,
                server_tick: 0,
            },
        );
        entities.push(e);
    }

    eprintln!(
        "server: listening on {server_addr}, K={k}, tick={tick_hz}Hz, duration={}s, tag={tag}",
        cli.duration_s
    );

    // CSV header
    let mut csv_file = cli.csv.as_ref().map(|p| {
        let mut f = File::create(p).expect("open csv");
        writeln!(
            f,
            "tick,wall_us,inter_tick_us,update_us,connections,pings_recv,pongs_sent"
        )
        .ok();
        f
    });

    let mut clock = TickClock::new(tick_hz);
    let start = Instant::now();
    let stop = start + duration;

    let mut tick_idx: u64 = 0;
    let mut tick_budget_us: Vec<u64> =
        Vec::with_capacity((duration.as_secs() * tick_hz as u64 + 16) as usize);
    let mut tick_spacing_us: Vec<u64> = Vec::with_capacity(tick_budget_us.capacity());

    // Connection count over time (track max).
    let mut max_conns = 0usize;

    // Drive the loop.
    while Instant::now() < stop {
        let inter = clock.wait();
        tick_spacing_us.push(inter.as_micros() as u64);

        // Mutate workload: randomize velocity (deterministic stream from
        // a small PRNG so we don't pull a crate). Also tag server_tick.
        let st = (tick_idx & 0xFFFF_FFFF) as u32;
        let mut rng = SplitMix64::new(0xDEAD_BEEF_CAFE_F00D ^ tick_idx);
        for e in &entities {
            if let Some(ws) = app.world.get_component_mut::<WorkloadState>(*e) {
                ws.vel_x = (rng.next() as f32 / u64::MAX as f32 - 0.5) * 4.0;
                ws.vel_y = (rng.next() as f32 / u64::MAX as f32 - 0.5) * 4.0;
                ws.vel_z = (rng.next() as f32 / u64::MAX as f32 - 0.5) * 4.0;
                ws.pos_x += ws.vel_x;
                ws.pos_y += ws.vel_y;
                ws.pos_z += ws.vel_z;
                ws.server_tick = st;
            }
        }

        // Drive one frame; measure how long the *frame* takes. The
        // breakdown by phase is not exposed today; the per-frame total
        // is a fair proxy and the LateUpdate net_sync dominates by
        // construction.
        let t0 = Instant::now();
        app.update();
        let dt = t0.elapsed();
        tick_budget_us.push(dt.as_micros() as u64);

        let conns = app.world.resource::<Net>().connections().len();
        if conns > max_conns {
            max_conns = conns;
        }

        let pings_recv_total = pings_recv.load(Ordering::Relaxed);
        let pongs_sent_total = pongs_sent.load(Ordering::Relaxed);

        if let Some(f) = csv_file.as_mut() {
            writeln!(
                f,
                "{tick_idx},{wall},{inter},{update},{conns},{pings_recv_total},{pongs_sent_total}",
                wall = start.elapsed().as_micros(),
                inter = inter.as_micros(),
                update = dt.as_micros(),
            )
            .ok();
        }

        tick_idx += 1;
    }

    if let Some(f) = csv_file.as_mut() {
        f.flush().ok();
    }

    let ps = proc_stats();
    // Note: ReplicationClock advances once per `net_sync_server` call
    // (i.e. once per `LateUpdate`). It is a tick counter, not a wall
    // measurement; we read its current value for reporting.
    let replication_clock_ticks = {
        use acacia_net::replication::ReplicationClock;
        app.world
            .get_resource::<ReplicationClock>()
            .map(|c| c.current())
            .unwrap_or(0)
    };

    let mut budgets = tick_budget_us.clone();
    let summary = ServerSummary {
        tag,
        n_clients_configured: cli.n_clients,
        k_entities: k,
        ticks_run: tick_idx,
        tick_budget_us_p50: percentile_u64(&mut budgets, 0.50),
        tick_budget_us_p95: percentile_u64(&mut budgets, 0.95),
        tick_budget_us_max: percentile_u64(&mut budgets, 1.0),
        tick_jitter_us_stddev: stddev(&tick_spacing_us),
        tick_spacing_us_mean: mean(&tick_spacing_us),
        pongs_sent: pongs_sent.load(Ordering::Relaxed),
        pings_received: pings_recv.load(Ordering::Relaxed),
        replication_clock_ticks,
        cpu_user_us: ps.cpu_user_us,
        cpu_sys_us: ps.cpu_sys_us,
        rss_max_kb: ps.rss_kb,
        connections_seen: max_conns,
    };
    println!(
        "{}",
        serde_json::to_string(&Summary::Server(summary)).unwrap()
    );

    Ok(())
}

// ---------------------------------------------------------------------------
// Client mode
// ---------------------------------------------------------------------------

fn run_client(cli: &Cli) -> Result<(), String> {
    let tag = cli.condition.clone();
    let server_addr = cli.server_addr;
    let k = cli.k_entities;
    let ping_hz = cli.ping_hz;
    let input_hz = cli.input_hz;
    let duration = Duration::from_secs(cli.duration_s);
    let client_index = cli.client_index;

    let mut app = App::new();
    // W9 S-C1: net-stress dials a peer with a self-signed cert; opt in to
    // the insecure verifier explicitly.
    let plugin = NetPlugin::new()
        .transport(TransportChoice::QuicClientInsecure)
        .same_thread();

    let rep = ReplicationPlugin::client(&plugin);
    rep.replicate::<WorkloadState>();

    let ping_handle = plugin.send::<PingProbe>(ChannelKind::ReliableUnordered);
    plugin.recv::<PongProbe>(ChannelKind::ReliableUnordered);

    let input_handle = plugin.send::<InputProbe>(ChannelKind::Unreliable);

    app.add_plugin(plugin);
    app.add_plugin(rep);

    app.run_once();

    let ping_tx = ping_handle.get();
    let input_tx = input_handle.get();

    // Pre-spawn the K replicated entities with matching ids.
    // The replication contract is "entity id round-trips", so we spawn
    // empty entities to consume the same id slots.
    let mut entities: Vec<Entity> = Vec::with_capacity(k);
    for _ in 0..k {
        entities.push(app.world.spawn());
    }

    let connect_start = Instant::now();
    let conn = app
        .world
        .resource::<Net>()
        .connect(server_addr)
        .map_err(|e| format!("Net::connect: {e}"))?;

    // Wait for `Connected`. Drive frames until we see the event or 5s
    // elapses.
    let connect_deadline = connect_start + Duration::from_secs(5);
    let mut conn_time = Duration::ZERO;
    let mut connected = false;
    while Instant::now() < connect_deadline {
        app.update();
        if let Some(events) = app.world.read_events::<NetEvent>() {
            for ev in events {
                if let NetEvent::Connected { conn: c, addr: _ } = ev {
                    if *c == conn {
                        conn_time = connect_start.elapsed();
                        connected = true;
                    }
                }
            }
        }
        if connected {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    if !connected {
        eprintln!("client {client_index}: never observed Connected within 5s");
        let summary = ClientSummary {
            tag,
            client_index,
            k_entities: k,
            connect_time_us: 0,
            ticks_run: 0,
            pings_sent: 0,
            pongs_received: 0,
            rtt_us_p50: 0,
            rtt_us_p95: 0,
            rtt_us_max: 0,
            distinct_server_ticks_seen: 0,
            missed_snapshots: 0,
            last_server_tick: 0,
            cpu_user_us: 0,
            cpu_sys_us: 0,
            rss_max_kb: 0,
        };
        println!(
            "{}",
            serde_json::to_string(&Summary::Client(summary)).unwrap()
        );
        return Ok(());
    }

    eprintln!(
        "client {client_index}: connected to {server_addr} in {}us, tag={tag}",
        conn_time.as_micros()
    );

    // CSV: per-tick (sparse) row.
    let mut csv_file = cli.csv.as_ref().map(|p| {
        let mut f = File::create(p).expect("open csv");
        writeln!(
            f,
            "tick,wall_us,update_us,pongs_drained,server_tick,rtt_sample_us"
        )
        .ok();
        f
    });

    // We drive the client at the server tick rate so replication doesn't
    // lag for trivial reasons. Default tick = 60Hz on client, regardless
    // of server, so we read more often than we mutate.
    let mut clock = TickClock::new(60);
    let start = Instant::now();
    let stop = start + duration;

    let mut ping_clock = TickClock::new(ping_hz.max(1));
    let mut input_clock = if input_hz > 0 {
        Some(TickClock::new(input_hz))
    } else {
        None
    };

    let mut pings_sent: u64 = 0;
    let mut next_seq: u32 = 0;
    let mut input_seq: u32 = 0;
    // RTT samples in microseconds.
    let mut rtts_us: Vec<u64> =
        Vec::with_capacity((ping_hz.max(1) as u64 * cli.duration_s) as usize);
    let mut pongs_received: u64 = 0;
    let mut tick_idx: u64 = 0;
    let mut distinct_ticks = std::collections::HashSet::<u32>::new();
    let mut last_server_tick: u32 = 0;
    let mut missed_snapshots: u64 = 0;

    let now_nanos = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    };

    while Instant::now() < stop {
        clock.wait();

        // Maybe send a ping.
        let send_ping = Instant::now() >= ping_clock.next;
        if send_ping {
            ping_clock.wait();
            let t_sent = now_nanos();
            if ping_tx
                .send(
                    conn,
                    PingProbe {
                        seq: next_seq,
                        t_sent,
                    },
                )
                .is_ok()
            {
                pings_sent += 1;
                next_seq = next_seq.wrapping_add(1);
            }
        }

        // Maybe send an input.
        if let Some(ic) = input_clock.as_mut() {
            if Instant::now() >= ic.next {
                ic.wait();
                let _ = input_tx.send(
                    conn,
                    InputProbe {
                        seq: input_seq,
                        move_x: 0.0,
                        move_y: 0.0,
                    },
                );
                input_seq = input_seq.wrapping_add(1);
            }
        }

        // Frame.
        let t0 = Instant::now();
        app.update();
        let dt = t0.elapsed();

        // Drain pongs, compute RTT.
        let mut last_rtt: u64 = 0;
        if let Some(inbox) = app.world.get_resource::<NetInbox<PongProbe>>() {
            for p in inbox.drain() {
                pongs_received += 1;
                let now = now_nanos();
                if now >= p.message.t_sent {
                    let rtt_ns = now - p.message.t_sent;
                    let rtt_us = (rtt_ns / 1_000) as u64;
                    rtts_us.push(rtt_us);
                    last_rtt = rtt_us;
                }
            }
        }

        // Observe replication state on entity 0 to count distinct ticks
        // seen and any apparent gaps.
        let mut current_server_tick: u32 = 0;
        if let Some(ws) = app.world.get_component::<WorkloadState>(entities[0]) {
            current_server_tick = ws.server_tick;
            if current_server_tick != last_server_tick {
                distinct_ticks.insert(current_server_tick);
                if last_server_tick > 0 {
                    let step = current_server_tick.wrapping_sub(last_server_tick);
                    // We expect step == 1 if every snapshot is delivered.
                    // Anything > 2 is a "missed" snapshot. > 0xF000_0000
                    // is a wrap or stale; ignore.
                    if step > 1 && step < 0xF000_0000 {
                        missed_snapshots += step as u64 - 1;
                    }
                }
                last_server_tick = current_server_tick;
            }
        }

        if let Some(f) = csv_file.as_mut() {
            writeln!(
                f,
                "{tick_idx},{wall},{update},{drained},{stick},{rtt}",
                wall = start.elapsed().as_micros(),
                update = dt.as_micros(),
                drained = 0, // we drained inline above
                stick = current_server_tick,
                rtt = last_rtt,
            )
            .ok();
        }

        tick_idx += 1;
    }

    if let Some(f) = csv_file.as_mut() {
        f.flush().ok();
    }

    let mut sorted_rtts = rtts_us.clone();
    let ps = proc_stats();
    let summary = ClientSummary {
        tag,
        client_index,
        k_entities: k,
        connect_time_us: conn_time.as_micros() as u64,
        ticks_run: tick_idx,
        pings_sent,
        pongs_received,
        rtt_us_p50: percentile_u64(&mut sorted_rtts, 0.50),
        rtt_us_p95: percentile_u64(&mut sorted_rtts, 0.95),
        rtt_us_max: percentile_u64(&mut sorted_rtts, 1.0),
        distinct_server_ticks_seen: distinct_ticks.len() as u64,
        missed_snapshots,
        last_server_tick,
        cpu_user_us: ps.cpu_user_us,
        cpu_sys_us: ps.cpu_sys_us,
        rss_max_kb: ps.rss_kb,
    };
    println!(
        "{}",
        serde_json::to_string(&Summary::Client(summary)).unwrap()
    );

    Ok(())
}

// ---------------------------------------------------------------------------
// Harness mode
// ---------------------------------------------------------------------------

fn run_harness(cli: &Cli) -> Result<(), String> {
    std::fs::create_dir_all(&cli.out_dir).map_err(|e| format!("mkdir {}: {}", cli.out_dir, e))?;

    let bin = cli
        .bin
        .clone()
        .unwrap_or_else(|| std::env::current_exe().unwrap().to_string_lossy().into());

    eprintln!(
        "harness: N={}, K={}, tick={}Hz, ping={}Hz, input={}Hz, duration={}s, condition={}, bin={}",
        cli.n_clients,
        cli.k_entities,
        cli.tick_hz,
        cli.ping_hz,
        cli.input_hz,
        cli.duration_s,
        cli.condition,
        bin
    );

    // Spawn server.
    let server_csv = format!(
        "{}/server_n{}_k{}_{}.csv",
        cli.out_dir, cli.n_clients, cli.k_entities, cli.condition
    );
    let mut server_child = spawn_child(
        &bin,
        &[
            "--mode",
            "server",
            "--addr",
            &cli.server_addr.to_string(),
            "--k",
            &cli.k_entities.to_string(),
            "--tick-hz",
            &cli.tick_hz.to_string(),
            // Server runs slightly longer than the duration so clients have
            // a clean target through to the end.
            "--duration",
            &(cli.duration_s + 2).to_string(),
            "--condition",
            &cli.condition,
            "--csv",
            &server_csv,
            "--n",
            &cli.n_clients.to_string(),
        ],
    )?;

    // Give the server a moment to bind.
    std::thread::sleep(Duration::from_millis(500));

    // Spawn clients in a single shot. Each gets a per-client CSV path.
    let mut client_children: Vec<(usize, Child)> = Vec::with_capacity(cli.n_clients);
    for i in 0..cli.n_clients {
        let csv = format!(
            "{}/client{:03}_n{}_k{}_{}.csv",
            cli.out_dir, i, cli.n_clients, cli.k_entities, cli.condition
        );
        let mut args = vec![
            "--mode".into(),
            "client".into(),
            "--addr".into(),
            cli.server_addr.to_string(),
            "--k".into(),
            cli.k_entities.to_string(),
            "--ping-hz".into(),
            cli.ping_hz.to_string(),
            "--input-hz".into(),
            cli.input_hz.to_string(),
            "--duration".into(),
            cli.duration_s.to_string(),
            "--condition".into(),
            cli.condition.clone(),
            "--csv".into(),
            csv,
            "--client-index".into(),
            i.to_string(),
        ];
        let args_ref: Vec<&str> = args.iter_mut().map(|s| s.as_str()).collect();
        let child = spawn_child(&bin, &args_ref)?;
        client_children.push((i, child));
    }

    // Concurrently collect stdout from each child (the summary JSON line).
    let (tx, rx) = mpsc::channel::<(String, String)>();
    let server_stdout = server_child.stdout.take().unwrap();
    let server_tx = tx.clone();
    thread::spawn(move || {
        let reader = BufReader::new(server_stdout);
        for line in reader.lines().map_while(Result::ok) {
            // Only the JSON summary line starts with '{'; eprintln logs
            // go to stderr and don't show up here.
            if line.starts_with('{') {
                let _ = server_tx.send(("server".into(), line));
            }
        }
    });
    for (i, child) in &mut client_children {
        let i = *i;
        let stdout = child.stdout.take().unwrap();
        let tx = tx.clone();
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if line.starts_with('{') {
                    let _ = tx.send((format!("client{i}"), line));
                }
            }
        });
    }
    drop(tx);

    // Wait for all children to exit. Set a wall-clock deadline a bit
    // beyond the configured duration.
    let wall_deadline = Instant::now() + Duration::from_secs(cli.duration_s + 30);
    // Wait clients first.
    for (i, child) in &mut client_children {
        let remaining = wall_deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            eprintln!("harness: deadline; killing client {i}");
            let _ = child.kill();
        }
        match wait_with_timeout(child, remaining) {
            Ok(status) => {
                if !status.success() {
                    eprintln!("harness: client {i} exited with {status}");
                }
            }
            Err(_) => {
                eprintln!("harness: client {i} timed out; killing");
                let _ = child.kill();
            }
        }
    }
    // Then the server.
    let remaining = wall_deadline.saturating_duration_since(Instant::now());
    match wait_with_timeout(&mut server_child, remaining + Duration::from_secs(5)) {
        Ok(status) => {
            if !status.success() {
                eprintln!("harness: server exited with {status}");
            }
        }
        Err(_) => {
            eprintln!("harness: server timed out; killing");
            let _ = server_child.kill();
        }
    }

    // Drain summaries.
    let mut server_summary: Option<ServerSummary> = None;
    let mut client_summaries: Vec<ClientSummary> = Vec::new();
    while let Ok((label, line)) = rx.recv_timeout(Duration::from_millis(50)) {
        match serde_json::from_str::<Summary>(&line) {
            Ok(Summary::Server(s)) => server_summary = Some(s),
            Ok(Summary::Client(c)) => client_summaries.push(c),
            Err(e) => {
                eprintln!("harness: bad summary from {label}: {e} -- raw={line}");
            }
        }
    }

    // Sort clients by index for stable output.
    client_summaries.sort_by_key(|c| c.client_index);

    // Tabulate.
    print_markdown_table(
        &cli.condition,
        cli,
        server_summary.as_ref(),
        &client_summaries,
    );

    // Write a per-run JSON dump for downstream tooling.
    let dump_path = format!(
        "{}/summary_n{}_k{}_{}.json",
        cli.out_dir, cli.n_clients, cli.k_entities, cli.condition
    );
    let dump = serde_json::json!({
        "condition": cli.condition,
        "n_clients": cli.n_clients,
        "k_entities": cli.k_entities,
        "tick_hz": cli.tick_hz,
        "ping_hz": cli.ping_hz,
        "input_hz": cli.input_hz,
        "duration_s": cli.duration_s,
        "server": server_summary,
        "clients": client_summaries,
    });
    if let Err(e) = std::fs::write(&dump_path, serde_json::to_vec_pretty(&dump).unwrap()) {
        eprintln!("harness: cannot write {dump_path}: {e}");
    }
    Ok(())
}

fn spawn_child(bin: &str, args: &[&str]) -> Result<Child, String> {
    Command::new(bin)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("spawn {bin}: {e}"))
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Result<std::process::ExitStatus, ()> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    return Err(());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return Err(()),
        }
    }
}

fn print_markdown_table(
    condition: &str,
    cli: &Cli,
    server: Option<&ServerSummary>,
    clients: &[ClientSummary],
) {
    let n = cli.n_clients;
    let k = cli.k_entities;

    println!();
    println!(
        "## Run: N={n}, K={k}, condition={condition}, duration={}s, tick={}Hz",
        cli.duration_s, cli.tick_hz
    );
    println!();

    if let Some(s) = server {
        println!("### Server");
        println!();
        println!("| metric | value |");
        println!("| --- | --- |");
        println!("| ticks run | {} |", s.ticks_run);
        println!("| tick budget p50 (us) | {} |", s.tick_budget_us_p50);
        println!("| tick budget p95 (us) | {} |", s.tick_budget_us_p95);
        println!("| tick budget max (us) | {} |", s.tick_budget_us_max);
        println!("| tick spacing mean (us) | {:.1} |", s.tick_spacing_us_mean);
        println!(
            "| tick jitter stddev (us) | {:.1} |",
            s.tick_jitter_us_stddev
        );
        println!("| connections seen | {} |", s.connections_seen);
        println!("| repl clock ticks | {} |", s.replication_clock_ticks);
        println!("| cpu_user_us | {} |", s.cpu_user_us);
        println!("| cpu_sys_us | {} |", s.cpu_sys_us);
        println!("| rss_kb | {} |", s.rss_max_kb);
        println!();
    } else {
        println!("(no server summary received)");
    }

    println!("### Clients ({} reported)", clients.len());
    println!();
    println!("| idx | connect (us) | ticks | pings | pongs | rtt p50 (us) | rtt p95 (us) | snap | miss | last_stick | rss_kb |");
    println!("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    for c in clients {
        println!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            c.client_index,
            c.connect_time_us,
            c.ticks_run,
            c.pings_sent,
            c.pongs_received,
            c.rtt_us_p50,
            c.rtt_us_p95,
            c.distinct_server_ticks_seen,
            c.missed_snapshots,
            c.last_server_tick,
            c.rss_max_kb,
        );
    }

    // Aggregate.
    let connected = clients.iter().filter(|c| c.connect_time_us > 0).count();
    let mean_connect = if connected > 0 {
        clients
            .iter()
            .filter(|c| c.connect_time_us > 0)
            .map(|c| c.connect_time_us)
            .sum::<u64>()
            / connected as u64
    } else {
        0
    };
    let max_rtt = clients.iter().map(|c| c.rtt_us_max).max().unwrap_or(0);
    let p95_rtt_max = clients.iter().map(|c| c.rtt_us_p95).max().unwrap_or(0);
    let total_pongs: u64 = clients.iter().map(|c| c.pongs_received).sum();
    let total_pings: u64 = clients.iter().map(|c| c.pings_sent).sum();
    let total_missed: u64 = clients.iter().map(|c| c.missed_snapshots).sum();
    let total_snap: u64 = clients.iter().map(|c| c.distinct_server_ticks_seen).sum();

    println!();
    println!("### Aggregate");
    println!();
    println!("| metric | value |");
    println!("| --- | --- |");
    println!("| clients connected | {}/{} |", connected, clients.len());
    println!("| mean connect time (us) | {} |", mean_connect);
    println!("| pings sent (sum) | {} |", total_pings);
    println!("| pongs received (sum) | {} |", total_pongs);
    println!(
        "| pong loss rate | {:.3} |",
        if total_pings > 0 {
            1.0 - total_pongs as f64 / total_pings as f64
        } else {
            0.0
        }
    );
    println!("| rtt_p95 worst across clients (us) | {} |", p95_rtt_max);
    println!("| rtt_max worst across clients (us) | {} |", max_rtt);
    println!("| snapshots seen (sum) | {} |", total_snap);
    println!("| snapshots missed (sum) | {} |", total_missed);
    println!();

    // Stdout-friendly key=value summary for the parent harness to grep.
    let mut kv: HashMap<&str, String> = HashMap::new();
    kv.insert("n", n.to_string());
    kv.insert("k", k.to_string());
    kv.insert("condition", condition.to_string());
    kv.insert("connected", format!("{}/{}", connected, clients.len()));
    kv.insert("mean_connect_us", mean_connect.to_string());
    kv.insert("rtt_p95_max_us", p95_rtt_max.to_string());
    if let Some(s) = server {
        kv.insert("tick_p50_us", s.tick_budget_us_p50.to_string());
        kv.insert("tick_p95_us", s.tick_budget_us_p95.to_string());
        kv.insert("tick_max_us", s.tick_budget_us_max.to_string());
        kv.insert("tick_jitter_us", format!("{:.0}", s.tick_jitter_us_stddev));
        kv.insert("server_rss_kb", s.rss_max_kb.to_string());
    }
    let kv_str: String = kv
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(" ");
    println!("RUN_KV {kv_str}");
}

// ---------------------------------------------------------------------------
// Tiny PRNG so we don't pull a crate for one-line randomness.
// SplitMix64 (Vigna). Public domain, used in the JDK.
// ---------------------------------------------------------------------------

struct SplitMix64(u64);
impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
}

// ---------------------------------------------------------------------------
// Entry point.
// ---------------------------------------------------------------------------

fn main() {
    tracing_subscriber::fmt::try_init().ok();

    let cli = match Cli::parse() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("net-stress: {e}");
            eprintln!();
            eprintln!("{}", help_text());
            std::process::exit(2);
        }
    };

    let result = match cli.mode {
        Mode::Server => run_server(&cli),
        Mode::Client => run_client(&cli),
        Mode::Harness => run_harness(&cli),
    };

    if let Err(e) = result {
        eprintln!("net-stress: fatal: {e}");
        std::process::exit(1);
    }
}
