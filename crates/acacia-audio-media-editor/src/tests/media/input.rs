//! The rig on a real engine, mixer and capture session. Only the device stream
//! and the platform's permission answer are the test's: a synthetic microphone,
//! attached to the engine's own `AudioInput`, opens in place of a device.

use acacia_audio::engine::RawId as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_app::App;
use acacia_audio::input::testing::{SyntheticDevice, SyntheticMicrophone};
use acacia_audio::{
    Audio, AudioBackend, AudioBusId, AudioDeviceInfo, AudioDeviceKind, AudioError, AudioInput, AudioInputDiagnostics,
    AudioInputMonitorOptions, AudioInputOptions, AudioInputPermission, AudioInputProcessingCapabilities,
    AudioInputProcessingMode, AudioInputProcessingState, AudioInputProcessingStatus, AudioInputSession, AudioMixer,
    AudioPcmOptions, AudioPlaybackState, AudioVoiceId, engine::AudioState,
};

use super::backend::{InputBackend, LiveInput};
use super::close_workload::MIXER;
use super::rig::{InputCommand, InputRig};
use super::{InputForm, InputStatus, lines, next_mode};
use crate::media::worker::Rig;
use acacia_audio_session_editor::output::PreviewOutput;

#[path = "input/recording.rs"]
mod recording;

const DEVICE: &str = "test:microphone";
const BLOCK: usize = 480;

/// The window's list of devices is the host's, which no test can fill. The rest
/// is the live backend, with the microphone in whichever engine the rig holds: it
/// builds a new one whenever a capture ends.
struct Wired(SyntheticMicrophone);

impl Wired {
    fn attach(&self, app: &App) {
        app.world
            .resources()
            .borrow_mut::<AudioInput>()
            .unwrap()
            .attach_microphone(self.0.clone());
    }
}

impl InputBackend for Wired {
    fn permission(&self, app: &App) -> AudioInputPermission {
        self.attach(app);
        LiveInput.permission(app)
    }

    fn request_permission(&mut self, app: &mut App) -> Result<(), AudioError> {
        self.attach(app);
        LiveInput.request_permission(app)
    }

    fn capabilities(&self) -> Result<AudioInputProcessingCapabilities, AudioError> {
        Ok(AudioInputProcessingCapabilities {
            echo_cancellation: true,
            noise_suppression: false,
            automatic_gain_control: false,
        })
    }

    fn inputs(&self) -> Result<Vec<AudioDeviceInfo>, AudioError> {
        Ok(inputs())
    }

    fn open(&mut self, app: &mut App, options: &AudioInputOptions) -> Result<AudioInputSession, AudioError> {
        self.attach(app);
        LiveInput.open(app, options)
    }
}

fn inputs() -> Vec<AudioDeviceInfo> {
    vec![AudioDeviceInfo {
        id: DEVICE.to_owned(),
        backend: AudioBackend::CoreAudio,
        name: "Test Microphone".to_owned(),
        kind: AudioDeviceKind::Input,
        is_default: true,
        channels: Some(1),
        sample_rate: Some(48_000),
    }]
}

struct Bench {
    rig: InputRig,
    microphone: SyntheticMicrophone,
    playing: Arc<AtomicBool>,
}

fn bench(permission: AudioInputPermission) -> Bench {
    bench_on(SyntheticMicrophone::new(permission))
}

fn bench_on(microphone: SyntheticMicrophone) -> Bench {
    let playing = Arc::new(AtomicBool::new(false));
    let mut rig = InputRig::new(Box::new(Wired(microphone.clone())), playing.clone());
    rig.handle(InputCommand::Refresh {
        mixer: MIXER.to_owned(),
    });
    Bench {
        rig,
        microphone,
        playing,
    }
}

impl Bench {
    /// The monitor as the rig reports it, while one is running.
    fn monitor_voice(&self) -> Option<AudioVoiceId> {
        let capture = self.rig.status().capture?;
        Some(capture.monitor?.voice)
    }

    fn start(&mut self, options: AudioInputOptions) {
        self.rig.handle(InputCommand::Start {
            options,
            output: PreviewOutput::Manual,
        });
    }

    fn bus(&self, path: &str) -> AudioBusId {
        let status = self.rig.status();
        let found = status.buses.iter().find(|(_, name)| name == path);
        found.map(|(bus, _)| *bus).unwrap()
    }

    /// Monitor at `volume` on `bus` while the microphone speaks, and read what
    /// comes out of each bus.
    fn hear(&mut self, volume: f32, bus: AudioBusId, other: AudioBusId) -> (f32, f32) {
        let mut mixer = self.rig.app().world.resource_mut::<AudioMixer>();
        let options = AudioPcmOptions {
            capacity_frames: 96_000,
        };
        let mut on_bus = mixer.subscribe_pcm(bus, options).unwrap();
        let mut on_other = mixer.subscribe_pcm(other, options).unwrap();
        self.rig.handle(InputCommand::Monitor(AudioInputMonitorOptions {
            bus,
            volume,
            ..AudioInputMonitorOptions::default()
        }));
        assert_eq!(self.rig.status().message, "");
        let (mut last, mut loudest_elsewhere) = (0.0_f32, 0.0_f32);
        let mut read = vec![0.0; 96_000];
        for _ in 0..50 {
            self.microphone.speak(&[0.25; BLOCK]);
            self.rig.render(BLOCK);
            let frames = on_bus.read(&mut read).unwrap().frames;
            let channels = usize::from(on_bus.format().channels);
            if frames > 0 {
                last = read[(frames - 1) * channels].abs();
            }
            let frames = on_other.read(&mut read).unwrap().frames;
            let channels = usize::from(on_other.format().channels);
            for sample in &read[..frames * channels] {
                loudest_elsewhere = loudest_elsewhere.max(sample.abs());
            }
        }
        self.rig.handle(InputCommand::StopMonitor);
        self.rig.render(BLOCK);
        (last, loudest_elsewhere)
    }
}

#[test]
fn nothing_opens_until_start_is_asked_for() {
    // The source channel has to exist on the device, which the session checks.
    let mut bench = bench_on(SyntheticMicrophone::on_device(
        AudioInputPermission::Granted,
        SyntheticDevice {
            channels: 2,
            ..Default::default()
        },
    ));
    for _ in 0..3 {
        bench.rig.tick();
    }
    bench.rig.handle(InputCommand::Refresh {
        mixer: MIXER.to_owned(),
    });
    assert!(bench.microphone.opened().is_empty());
    assert_eq!(bench.rig.status().capture, None);

    let options = AudioInputOptions {
        device: Some(DEVICE.to_owned()),
        channels: 2,
        source_channel: Some(1),
        sample_rate: Some(44_100),
        latency_ms: 250,
        buffer_size: 128,
        ..AudioInputOptions::default()
    };
    bench.start(options.clone());
    assert_eq!(bench.microphone.opened(), [options]);
    let capture = bench.rig.status().capture.unwrap();
    let format = capture.format.unwrap();
    assert_eq!((format.sample_rate, format.channels), (44_100, 2));
    assert_eq!(format.capture_channels, 1);
    assert!(bench.microphone.is_open());
}

#[test]
fn a_denied_microphone_opens_nothing_and_says_what_to_do() {
    let mut bench = bench(AudioInputPermission::Denied);
    bench.start(AudioInputOptions::default());
    let status = bench.rig.status();
    assert!(bench.microphone.opened().is_empty());
    assert_eq!(status.capture, None);
    assert_eq!(status.permission, AudioInputPermission::Denied);
    assert!(status.message.contains("system settings"), "{status:?}");

    bench.microphone.answer(AudioInputPermission::Granted);
    bench.start(AudioInputOptions::default());
    assert_eq!(bench.rig.status().message, "");
    assert!(bench.rig.status().capture.is_some());
}

#[test]
fn asking_for_the_microphone_is_answered_either_way() {
    let mut bench = bench(AudioInputPermission::Undetermined);
    bench.start(AudioInputOptions::default());
    assert!(bench.rig.status().message.contains("Ask"));
    assert_eq!(bench.microphone.requests(), 0);

    bench.rig.handle(InputCommand::Ask);
    assert_eq!(bench.rig.status().permission, AudioInputPermission::Pending);
    assert_eq!(bench.microphone.requests(), 1);
    bench.start(AudioInputOptions::default());
    assert!(bench.rig.status().message.contains("has not come"));

    bench.microphone.answer(AudioInputPermission::Denied);
    assert_eq!(bench.rig.status().permission, AudioInputPermission::Denied);
    bench.start(AudioInputOptions::default());
    assert!(bench.microphone.opened().is_empty());

    // The platform will not ask again, and only the system settings change it.
    bench.rig.handle(InputCommand::Ask);
    assert!(bench.rig.status().message.contains("system settings"));
    assert_eq!(bench.microphone.requests(), 1);

    bench.microphone.answer(AudioInputPermission::Granted);
    bench.start(AudioInputOptions::default());
    assert!(bench.rig.status().capture.is_some());
}

#[test]
fn a_device_that_will_not_open_leaves_nothing_behind() {
    let mut bench = bench(AudioInputPermission::Granted);
    bench.microphone.refuse("device", "is busy");
    bench.start(AudioInputOptions::default());
    let status = bench.rig.status();
    assert_eq!(status.capture, None);
    assert!(status.message.contains("is busy"), "{status:?}");
    assert!(!bench.microphone.is_open());
}

#[test]
fn a_lost_device_ends_the_capture_and_says_why() {
    let mut bench = bench(AudioInputPermission::Granted);
    bench.start(AudioInputOptions::default());
    let master = bench.bus("Master");
    bench.rig.handle(InputCommand::Monitor(AudioInputMonitorOptions {
        bus: master,
        ..AudioInputMonitorOptions::default()
    }));
    let voice = bench.monitor_voice().unwrap();

    bench.microphone.lose("the cable came out");
    bench.rig.tick();
    let status = bench.rig.status();
    assert_eq!(status.capture, None);
    assert!(status.message.contains("the cable came out"), "{status:?}");
    assert!(!bench.microphone.is_open());
    let audio_audio = bench.rig.app().world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert_eq!(audio.voice_state(voice), AudioPlaybackState::Invalid);
    drop(audio_audio);

    bench.start(AudioInputOptions::default());
    assert_eq!(bench.rig.status().message, "");
    assert!(bench.rig.status().capture.is_some());
}

#[test]
fn monitoring_ends_apart_from_the_capture_and_with_it() {
    let mut bench = bench(AudioInputPermission::Granted);
    let options = AudioInputMonitorOptions::default();
    bench.rig.handle(InputCommand::Monitor(options.clone()));
    assert!(bench.rig.status().message.contains("Start the capture"));

    bench.start(AudioInputOptions::default());
    bench.rig.handle(InputCommand::Monitor(options.clone()));
    let voice = bench.monitor_voice().unwrap();
    for _ in 0..10 {
        bench.microphone.speak(&[0.25; BLOCK]);
        bench.rig.render(BLOCK);
    }
    let state = |bench: &mut Bench| {
        let audio_audio = bench.rig.app().world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        audio.voice_state(voice)
    };
    assert_eq!(state(&mut bench), AudioPlaybackState::Playing);
    let capture = bench.rig.status().capture.unwrap();
    assert_eq!(capture.monitor.unwrap().voice, voice);

    bench.rig.handle(InputCommand::StopMonitor);
    bench.rig.render(BLOCK);
    assert_eq!(state(&mut bench), AudioPlaybackState::Invalid);
    let capture = bench.rig.status().capture.unwrap();
    assert_eq!(capture.monitor, None);
    assert!(bench.microphone.is_open());

    bench.rig.handle(InputCommand::Monitor(options));
    assert!(bench.monitor_voice().is_some());
    bench.rig.handle(InputCommand::Stop);
    assert_eq!(bench.rig.status().capture, None);
    assert!(!bench.microphone.is_open());

    bench.start(AudioInputOptions::default());
    assert!(bench.microphone.is_open());
    let microphone = bench.microphone.clone();
    drop(bench);
    assert!(!microphone.is_open());
}

#[test]
fn the_input_reaches_the_selected_bus_at_its_gain() {
    let mut bench = bench(AudioInputPermission::Granted);
    bench.start(AudioInputOptions::default());
    let (music, sfx) = (bench.bus("Music"), bench.bus("SFX"));
    assert_ne!(music, sfx);

    let (full, elsewhere) = bench.hear(1.0, music, sfx);
    assert!(full > 0.05, "Music heard {full}");
    assert_eq!(elsewhere, 0.0);

    let (half, elsewhere) = bench.hear(0.5, music, sfx);
    assert!((half / full - 0.5).abs() < 0.01, "{half} against {full}");
    assert_eq!(elsewhere, 0.0);

    let (on_sfx, elsewhere) = bench.hear(1.0, sfx, music);
    assert!(on_sfx > 0.05, "SFX heard {on_sfx}");
    assert_eq!(elsewhere, 0.0);
}

#[test]
fn the_game_takes_the_input_back() {
    let mut bench = bench(AudioInputPermission::Granted);
    bench.playing.store(true, Ordering::Release);
    bench.start(AudioInputOptions::default());
    assert!(bench.microphone.opened().is_empty());
    assert!(bench.rig.status().message.contains("game"));

    bench.playing.store(false, Ordering::Release);
    bench.start(AudioInputOptions::default());
    assert!(bench.rig.status().capture.is_some());
    bench.playing.store(true, Ordering::Release);
    bench.rig.tick();
    assert_eq!(bench.rig.status().capture, None);
    assert!(!bench.microphone.is_open());
    assert!(bench.rig.status().message.contains("game"));
}

#[test]
fn a_mixer_that_will_not_load_is_reported() {
    let mut bench = bench(AudioInputPermission::Granted);
    bench.rig.handle(InputCommand::Refresh {
        mixer: "[[buses".to_owned(),
    });
    let status = bench.rig.status();
    assert!(!status.message.is_empty());
    assert!(status.buses.iter().any(|(_, path)| path == "Music"));
}

/// Position and format come from the session. The monitor counters and the
/// processing state only a device and a platform can move, so those are set on
/// the status the window reads.
#[test]
fn the_window_text_shows_format_counters_and_support() {
    let mut bench = bench_on(SyntheticMicrophone::on_device(
        AudioInputPermission::Granted,
        SyntheticDevice {
            channels: 2,
            sample_rate: 44_100,
            ..Default::default()
        },
    ));
    bench.start(AudioInputOptions::default());
    bench.microphone.speak(&[0.0; 960 * 2]);
    let music = bench.bus("Music");
    bench.rig.handle(InputCommand::Monitor(AudioInputMonitorOptions {
        bus: music,
        volume: 0.5,
        ..AudioInputMonitorOptions::default()
    }));
    let mut status = bench.rig.status();
    let capture = status.capture.as_mut().unwrap();
    capture.diagnostics = AudioInputDiagnostics {
        monitor_overflow_frames: 5,
        monitor_underrun_frames: 7,
        ..capture.diagnostics
    };
    capture.processing = Some(AudioInputProcessingStatus {
        echo_cancellation: AudioInputProcessingState::Enabled,
        noise_suppression: AudioInputProcessingState::Disabled,
        automatic_gain_control: AudioInputProcessingState::Unknown,
    });
    let shown = lines(&status, &InputForm::default(), "");
    let line = |name: &str| {
        let found = shown.iter().find(|(binding, _)| *binding == name);
        found.map(|(_, text)| text.as_str()).unwrap()
    };
    assert_eq!(line("input-permission"), "Microphone: allowed.");
    assert_eq!(line("input-device"), "Device: The default input.");
    assert!(line("input-state").starts_with("Capturing: 960 frames"));
    assert!(line("input-format").contains("Test Microphone: 44100 Hz, 2 channels"));
    assert!(line("input-format").contains("48000 Hz, 1 channels delivered"));
    assert!(line("input-counters").contains("Overflows: 0 (0 frames)"));
    assert!(line("input-counters").contains("5 frames over, 7 frames under"));
    assert!(line("input-processing").contains("echo cancellation supported"));
    assert!(line("input-processing").contains("noise suppression not supported"));
    assert!(line("input-processing").contains("Now: echo cancellation on"));
    assert_eq!(line("input-monitor"), "Monitoring on Music at 0.50.");

    let idle = lines(&InputStatus::default(), &InputForm::default(), "typed badly");
    let line = |name: &str| {
        let found = idle.iter().find(|(binding, _)| *binding == name);
        found.map(|(_, text)| text.as_str()).unwrap()
    };
    assert_eq!(line("input-state"), "Not capturing.");
    assert_eq!(line("input-counters"), "");
    assert_eq!(line("input-monitor"), "Monitor off.");
    assert_eq!(line("input-message"), "typed badly");
}

#[test]
fn a_full_ring_counts_what_it_drops() {
    let mut bench = bench(AudioInputPermission::Granted);
    bench.start(AudioInputOptions {
        latency_ms: 10,
        ..AudioInputOptions::default()
    });
    bench.microphone.speak(&[0.0; 480 + 32]);
    bench.microphone.speak(&[0.0; 32]);
    let capture = bench.rig.status().capture.unwrap();
    assert_eq!(capture.position.captured, 480);
    assert_eq!(capture.diagnostics.overflows, 2);
    assert_eq!(capture.diagnostics.overflow_frames, 64);
}

#[test]
fn the_form_means_the_runtime_defaults_until_it_is_filled_in() {
    let mut form = InputForm::default();
    assert_eq!(form.options().unwrap(), AudioInputOptions::default());
    assert_eq!(form.monitor(&[]).unwrap(), AudioInputMonitorOptions::default());

    form.channels = "2".to_owned();
    form.source = " 1 ".to_owned();
    form.rate = "44100".to_owned();
    form.latency = "250".to_owned();
    form.buffer = "128".to_owned();
    form.echo = next_mode(form.echo);
    let options = form.options().unwrap();
    assert_eq!(options.channels, 2);
    assert_eq!(options.source_channel, Some(1));
    assert_eq!(options.sample_rate, Some(44_100));
    assert_eq!(options.latency_ms, 250);
    assert_eq!(options.buffer_size, 128);
    assert_eq!(
        options.processing.echo_cancellation,
        AudioInputProcessingMode::Preferred
    );

    form.rate = "soon".to_owned();
    assert!(form.options().unwrap_err().contains("'soon'"));
    form.rate.clear();
    form.channels = "-1".to_owned();
    assert!(form.options().unwrap_err().contains("'-1'"));

    let buses = [
        (AudioBusId::MASTER, "Master".to_owned()),
        (AudioBusId::from_raw(1), "Music".to_owned()),
    ];
    form.next_bus(&buses);
    form.next_bus(&buses);
    form.volume = "0.5".to_owned();
    form.monitor_latency = "40".to_owned();
    let monitor = form.monitor(&buses).unwrap();
    assert_eq!(monitor.bus, AudioBusId::from_raw(1));
    assert_eq!(monitor.volume, 0.5);
    assert_eq!(monitor.latency_ms, 40);
    assert!(form.monitor(&buses[..1]).unwrap_err().contains("Music"));
    form.next_bus(&buses);
    assert_eq!(form.bus, None);
}

#[test]
fn the_device_and_the_modes_go_round() {
    let inputs = inputs();
    let mut form = InputForm::default();
    form.next_device(&inputs);
    assert_eq!(form.device.as_deref(), Some(DEVICE));
    form.next_device(&inputs);
    assert_eq!(form.device, None);
    form.device = Some("unplugged".to_owned());
    form.next_device(&inputs);
    assert_eq!(form.device, None);

    let start = AudioInputProcessingMode::default();
    let mut mode = next_mode(start);
    let mut steps = 1;
    while mode != start {
        mode = next_mode(mode);
        steps += 1;
    }
    assert_eq!(steps, 4);
}

/// The real input, as far as a machine with no microphone and no output device
/// takes it: the runtime's own refusal comes back in words.
#[test]
fn the_live_input_refuses_with_the_runtimes_reason() {
    let playing = Arc::new(AtomicBool::new(false));
    let mut rig = InputRig::new(Box::new(LiveInput), playing);
    rig.handle(InputCommand::Start {
        options: AudioInputOptions::default(),
        output: PreviewOutput::Manual,
    });
    let status = rig.status();
    assert_eq!(status.capture, None);
    let expected = if status.permission == AudioInputPermission::Granted {
        "manual rendering"
    } else {
        "microphone"
    };
    assert!(status.message.contains(expected), "{status:?}");
}

#[test]
fn the_worker_reports_the_mixer_and_stops_when_dropped() {
    super::close_workload::run(false);
}

#[test]
fn audio_input_window_on_update_writes_bindings() {
    use acacia_editor_protocol::routes::api;
    use acacia_editor_rs::json;

    use crate::editor::Editor;

    let editor = Editor::new(|route, _| match route {
        api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => Ok(json!({ "playing": false })),
        _ => Err(format!("No route '{route}'")),
    })
    .with_panel_window();
    let window = "acacia-audio.audio-input";
    editor.call("windowOpen", json!(window));
    editor.call("windowPresent", json!({ window: 2 }));
    editor.call("windowVisibility", json!([window]));
    editor.call("windowUpdate", json!(0.0));
    editor.call("windowUpdate", json!(1.0e9));
    assert_eq!(editor.bound("input-state").as_deref(), Some("Not capturing."));
}
