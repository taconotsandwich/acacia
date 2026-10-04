#![cfg(all(feature = "jack", any(target_os = "linux", target_os = "macos")))]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    AudioBackend, AudioClip, AudioClock, AudioConfig, AudioInput, AudioInputOptions,
    AudioInputSession, AudioPlugin, AudioState, ChannelMixMatrix, PlayOptions, PlaybackState,
    VoiceMonitor,
};
use serde_json::{Value, json};

static SERVER_TEST: Mutex<()> = Mutex::new(());

struct DiscoveryProbe {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl DiscoveryProbe {
    fn start() -> Self {
        use cpal::traits::HostTrait;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::spawn(move || {
            while !stopping.load(Ordering::Acquire) {
                let _ = cpal::platform::JackHost::is_available();
                let _ = cpal::platform::JackHost::new();
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for DiscoveryProbe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.thread.take().unwrap().join().unwrap();
    }
}

fn control(mut request: Value) -> Value {
    request["pid"] = json!(std::process::id());
    let socket =
        std::env::var("ACACIA_JACK_TEST_CONTROL").expect("run through the isolated JACK fixture");
    let mut stream = UnixStream::connect(socket).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    serde_json::to_writer(&mut stream, &request).unwrap();
    stream.write_all(b"\n").unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    let reply: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(reply["ok"], true, "JACK fixture failed: {reply}");
    reply
}

fn duplex() -> (App, AudioInputSession, VoiceMonitor) {
    control(json!({"action": "restart"}));
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioConfig {
        output_backend: Some(AudioBackend::Jack),
        output_device: Some("jack:output".into()),
        buffer_size: 256,
        physical_voices: 2,
        ..Default::default()
    });
    app.add_plugin(AudioPlugin);
    let format = app
        .world
        .resource::<AudioState>()
        .output_format()
        .unwrap()
        .clone();
    assert_eq!(format.backend, AudioBackend::Jack);
    assert_eq!(format.sample_rate, 48000);
    let clip = AudioClip::buffered([0.125, -0.25].repeat(48000).into(), 48000, 2, 48000, 1.0);
    let voice = app
        .world
        .resource_mut::<AudioState>()
        .play(
            &clip,
            &PlayOptions {
                looping: true,
                mix_matrix: Some(ChannelMixMatrix::new(2, 2, vec![1.0, 0.0, 0.0, 1.0]).unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = app
        .world
        .resource::<AudioState>()
        .voice_monitor(voice)
        .unwrap();
    let clock = AudioClock(app.world.resource::<AudioClock>().0.clone());
    let capture = app
        .world
        .resource_mut::<AudioInput>()
        .open(
            &AudioInputOptions {
                device: Some("jack:input".into()),
                channels: 2,
                sample_rate: Some(48000),
                buffer_size: 256,
                ..Default::default()
            },
            &clock,
        )
        .unwrap();
    control(json!({"action": "connect"}));
    (app, capture, monitor)
}

fn read_signal(app: &mut App, capture: &mut AudioInputSession) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut pcm = [0.0; 2048];
    let mut matching = 0;
    let mut last_frame = [0.0; 2];
    let mut peak = 0.0_f32;
    while matching < 512 {
        app.update();
        let read = capture.read(&mut pcm).unwrap();
        for frame in pcm[..read.frames * 2].as_chunks::<2>().0 {
            last_frame = *frame;
            peak = peak.max(frame[0].abs()).max(frame[1].abs());
            if (frame[0] - 0.125).abs() < 0.001 && (frame[1] + 0.25).abs() < 0.001 {
                matching += 1;
            } else {
                matching = 0;
            }
        }
        assert!(
            Instant::now() < deadline,
            "stereo loopback did not arrive: last={last_frame:?}, peak={peak}, position={:?}, clock={}, error={:?}",
            capture.position(),
            app.world.resource::<AudioClock>().0.current_samples(),
            capture.error(),
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn assert_cleanup(app: App, capture: AudioInputSession) {
    drop(capture);
    drop(app);
    let state = control(json!({"action": "inspect"}));
    assert_eq!(
        state["ports"],
        json!([]),
        "Acacia JACK ports survived cleanup"
    );
}

#[test]
#[ignore = "requires the isolated JACK fixture"]
fn duplex_routes_stereo_through_buffer_changes_and_releases_only_owned_ports() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for _ in 0..3 {
        let (mut app, mut capture, _) = duplex();
        read_signal(&mut app, &mut capture);
        for frames in [512, 128, 256] {
            let before = capture.position().captured;
            control(json!({"action": "buffer", "frames": frames}));
            read_signal(&mut app, &mut capture);
            assert!(capture.position().captured > before);
        }
        assert_cleanup(app, capture);
    }
}

#[test]
#[ignore = "requires the isolated JACK fixture"]
fn duplex_recovers_after_server_restart_and_sample_rate_change() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (mut app, mut capture, monitor) = duplex();
    read_signal(&mut app, &mut capture);
    let discovery = DiscoveryProbe::start();
    for rate in [44100, 48000].repeat(3) {
        let before = app.world.resource::<AudioClock>().0.current_samples();
        let position = monitor.played_seconds();
        control(json!({"action": "restart", "rate": rate}));
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.update();
            let ready = app
                .world
                .resource::<AudioState>()
                .output_format()
                .is_some_and(|format| format.sample_rate == rate)
                && capture
                    .format()
                    .is_some_and(|format| format.device_sample_rate == rate)
                && capture.is_capturing()
                && app.world.resource::<AudioClock>().0.current_samples() > before;
            if ready {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "JACK duplex did not recover: {:?}",
                capture.error()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        control(json!({"action": "connect"}));
        read_signal(&mut app, &mut capture);
        let format = capture.format().unwrap();
        assert_eq!(format.capture_sample_rate, 48000);
        assert_eq!(format.sample_rate, 48000);
        assert!(monitor.played_seconds() >= position);
        assert_eq!(monitor.read().state, PlaybackState::Playing);
    }
    drop(discovery);
    assert_cleanup(app, capture);
}

#[test]
#[ignore = "requires the isolated JACK fixture"]
fn invalidated_stream_handles_cannot_be_resumed_after_server_restart() {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    control(json!({"action": "restart"}));
    let host = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    let input = host.default_input_device().unwrap();
    let output = host.default_output_device().unwrap();
    let (errors, notices) = std::sync::mpsc::channel();
    let input_errors = errors.clone();
    let input = input
        .build_input_stream(
            input.default_input_config().unwrap().config(),
            |_: &[f32], _| {},
            move |error| {
                let _ = input_errors.send(error.kind());
            },
            None,
        )
        .unwrap();
    let output = output
        .build_output_stream(
            output.default_output_config().unwrap().config(),
            |data: &mut [f32], _| data.fill(0.0),
            move |error| {
                let _ = errors.send(error.kind());
            },
            None,
        )
        .unwrap();
    input.play().unwrap();
    output.play().unwrap();
    control(json!({"action": "restart"}));
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut invalidated = 0;
    while invalidated < 2 {
        match notices
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap()
        {
            cpal::ErrorKind::StreamInvalidated => invalidated += 1,
            cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied => {}
            error => panic!("server restart reported {error:?} instead of invalidation"),
        }
    }
    for stream in [&input, &output] {
        for result in [
            stream.play(),
            stream.pause(),
            stream.buffer_size().map(|_| ()),
        ] {
            assert!(
                matches!(result, Err(error) if error.kind() == cpal::ErrorKind::StreamInvalidated)
            );
        }
    }
    drop(input);
    let closing = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    assert!(closing.default_input_device().is_none());
    assert!(closing.default_output_device().is_none());
    assert!(!cpal::available_hosts().contains(&cpal::HostId::Jack));
    drop(output);
    let recovered = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    assert!(recovered.default_input_device().is_some());
    assert!(recovered.default_output_device().is_some());
    assert_eq!(control(json!({"action": "inspect"}))["ports"], json!([]));
}
