//! Live-client workloads shared by correctness checks and quiet-host timing.

use std::{
    hint::black_box,
    io::Read,
    net::{SocketAddr, TcpListener, TcpStream},
    thread::sleep,
    time::{Duration, Instant},
};

use acacia_app::App;
use acacia_audio::{AudioLiveEdit, AudioPlugin};
use acacia_inspection::{
    InspectToken, InspectionRegistry, PlaySessionId, RemoteEndpoint, RemoteInspectConfig, RemoteInspectionServer,
};
use acacia_loader::AssetLoaderPlugin;

use crate::live::{LiveClient, LiveOptions, LiveStatus};

const TOKEN_HEX: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const PATIENCE: Duration = Duration::from_secs(20);
const CALLS: usize = 200;

pub struct Responsiveness {
    pub frame: Duration,
    pub drop: Duration,
}

pub(crate) struct SilentPeer {
    listener: TcpListener,
    pub(crate) accepted: Vec<TcpStream>,
}

impl SilentPeer {
    pub(crate) fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self {
            listener,
            accepted: Vec::new(),
        }
    }

    pub(crate) fn address(&self) -> SocketAddr {
        self.listener.local_addr().unwrap()
    }

    pub(crate) fn accept(&mut self) {
        if let Ok((stream, _)) = self.listener.accept() {
            // macOS sockets inherit the listener's nonblocking mode.
            stream.set_nonblocking(false).unwrap();
            self.accepted.push(stream);
        }
    }
}

fn token() -> InspectToken {
    InspectToken::from_hex(TOKEN_HEX).unwrap()
}

fn options() -> LiveOptions {
    LiveOptions {
        inspect_every: Duration::from_millis(30),
        stall_after: Duration::from_millis(100),
        give_up_after: Duration::from_secs(60),
        retry_every: Duration::from_millis(20),
    }
}

/// Exercise the public frame calls and client release against an actual silent socket.
pub fn stalled_peer(timed: bool) -> Responsiveness {
    acacia_benchmark_support::run_checked(move || stalled_peer_checked(timed))
}

fn stalled_peer_checked(timed: bool) -> Responsiveness {
    let mut peer = SilentPeer::new();
    let mut client = LiveClient::connect(RemoteEndpoint::Tcp(peer.address()), token(), options()).unwrap();

    acacia_benchmark_support::wait_until("the silent peer did not stall", Some(PATIENCE), || {
        peer.accept();
        client.update();
        if matches!(client.status(), LiveStatus::Stalled { .. }) {
            return Some(());
        }

        None
    });

    let mut slowest = Duration::ZERO;
    for _ in 0..CALLS {
        peer.accept();
        let call = timed.then(Instant::now);
        client.update();
        black_box(client.status());
        black_box(client.observation());
        let _ = black_box(client.send(AudioLiveEdit::MasterVolume { volume: 0.5 }));
        if let Some(call) = call {
            slowest = slowest.max(call.elapsed());
        }
        sleep(Duration::from_millis(2));
    }
    assert_eq!(peer.accepted.len(), 1);
    assert!(matches!(client.status(), LiveStatus::Stalled { .. }));
    assert!(client.observation().is_none());

    let drop_started = timed.then(Instant::now);
    drop(client);
    let drop_time = drop_started.map_or(Duration::ZERO, |started| started.elapsed());
    let stream = &mut peer.accepted[0];
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    assert!(!bytes.is_empty(), "the request did reach the peer");
    Responsiveness {
        frame: slowest,
        drop: drop_time,
    }
}

pub struct Pace {
    pub requests: u64,
    pub elapsed: Duration,
}

pub struct InspectionPacing {
    pub configured: Pace,
    pub minimum: Pace,
}

pub fn inspection_pacing(timed: bool) -> InspectionPacing {
    let mut service = Service::fixture();
    let configured = service.pace(options(), Duration::from_millis(600), timed);
    let minimum = service.pace(
        LiveOptions {
            inspect_every: Duration::ZERO,
            ..options()
        },
        Duration::from_millis(400),
        timed,
    );
    InspectionPacing { configured, minimum }
}

struct Service {
    app: App,
    server: RemoteInspectionServer,
    frame: u64,
    requests: u64,
}

impl Service {
    fn fixture() -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        let server = RemoteInspectionServer::bind(
            RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token()),
            PlaySessionId::fresh(),
            InspectionRegistry::from_linked(),
        )
        .unwrap();
        Self {
            app,
            server,
            frame: 0,
            requests: 0,
        }
    }

    fn poll(&mut self) {
        self.frame += 1;
        self.requests += self.server.drain(&mut self.app.world, self.frame) as u64;
    }

    fn pace(&mut self, options: LiveOptions, span: Duration, timed: bool) -> Pace {
        let mut client = LiveClient::connect(self.server.endpoint(), token(), options).unwrap();

        acacia_benchmark_support::wait_until("the first inspection did not arrive", Some(PATIENCE), || {
            if client.observation().is_some() {
                return Some(());
            }

            self.poll();
            client.update();

            None
        });
        assert!(matches!(client.status(), LiveStatus::Connected { .. }));
        let first_sequence = client.observation().unwrap().sequence;
        let requests = self.requests;
        let started = timed.then(Instant::now);
        acacia_benchmark_support::wait_until("inspections did not keep arriving", Some(PATIENCE), || {
            self.poll();
            client.update();
            if started.map_or_else(
                || client.observation().unwrap().sequence >= first_sequence + 2,
                |started| started.elapsed() >= span,
            ) {
                return Some(());
            }

            None
        });
        let elapsed = started.map_or(Duration::ZERO, |started| started.elapsed());
        let requests = self.requests - requests;
        assert!(client.observation().unwrap().sequence > first_sequence);
        Pace { requests, elapsed }
    }
}
