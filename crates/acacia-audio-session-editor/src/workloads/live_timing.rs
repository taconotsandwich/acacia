//! Live-client workloads shared by correctness checks and quiet-host timing.

use std::{
    hint::black_box,
    io::Read,
    net::{SocketAddr, TcpListener, TcpStream},
    thread::sleep,
    time::{Duration, Instant},
};

use acacia_app::App;
use acacia_audio::{
    AudioLiveContext, AudioLiveEdit, AudioLiveUpdate, AudioLiveUpdateOptions, AudioMixer,
    AudioPlugin, AudioState,
};
use acacia_loader::AssetLoaderPlugin;

use crate::live::{LiveClient, LiveEndpoint, LiveOptions, LiveStatus};

const TOKEN: &str = "12345678901234567890123456789012";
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
    let mut client = LiveClient::connect(
        LiveEndpoint {
            address: peer.address(),
            token: TOKEN.into(),
        },
        options(),
    )
    .unwrap();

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
    InspectionPacing {
        configured,
        minimum,
    }
}

struct Service {
    _app: App,
    state: AudioState,
    mixer: AudioMixer,
    service: AudioLiveUpdate,
}

impl Service {
    fn fixture() -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        let state = app.world.remove_resource::<AudioState>().unwrap();
        let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
        let service = AudioLiveUpdate::bind(AudioLiveUpdateOptions {
            token: TOKEN.into(),
            ..Default::default()
        })
        .unwrap();
        Self {
            _app: app,
            state,
            mixer,
            service,
        }
    }

    fn poll(&mut self) {
        let mut context = AudioLiveContext {
            audio: &mut self.state,
            mixer: &mut self.mixer,
            events: None,
            beat: None,
            input: None,
            processors: None,
            capture: None,
        };
        self.service.poll(&mut context).unwrap();
    }

    fn pace(&mut self, options: LiveOptions, span: Duration, timed: bool) -> Pace {
        let mut client = LiveClient::connect(
            LiveEndpoint {
                address: self.service.status().address,
                token: TOKEN.into(),
            },
            options,
        )
        .unwrap();

        acacia_benchmark_support::wait_until(
            "the first inspection did not arrive",
            Some(PATIENCE),
            || {
                if client.observation().is_some() {
                    return Some(());
                }

                self.poll();
                client.update();

                None
            },
        );
        assert!(matches!(client.status(), LiveStatus::Connected { .. }));
        let first_sequence = client.observation().unwrap().sequence;
        let requests = self.service.status().requests;
        let started = timed.then(Instant::now);
        acacia_benchmark_support::wait_until(
            "inspections did not keep arriving",
            Some(PATIENCE),
            || {
                self.poll();
                client.update();
                if started.map_or_else(
                    || client.observation().unwrap().sequence >= first_sequence + 2,
                    |started| started.elapsed() >= span,
                ) {
                    return Some(());
                }

                None
            },
        );
        let elapsed = started.map_or(Duration::ZERO, |started| started.elapsed());
        let requests = self.service.status().requests - requests;
        assert!(client.observation().unwrap().sequence > first_sequence);
        Pace { requests, elapsed }
    }
}
