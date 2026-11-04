//! The rig on a real engine and mixer. The runtime's capture and its permission
//! answer need a device and a platform, so the microphone here is the test's:
//! it says what a real one would say, and its samples go through the mixer as
//! the runtime's monitor sends them, on a stream voice with the same options.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    AudioBackend, AudioDeviceInfo, AudioDeviceKind, AudioError, AudioInputDiagnostics,
    AudioInputFormat, AudioInputMonitorOptions, AudioInputOptions, AudioInputPermission,
    AudioInputPosition, AudioInputProcessingCapabilities, AudioInputProcessingMode,
    AudioInputProcessingState, AudioInputProcessingStatus, AudioMixer, AudioPcmOptions,
    AudioPcmStream, AudioPcmStreamOptions, AudioState, BusId, Fade, VoiceId, VoiceState,
};

use super::backend::{InputBackend, InputCapture, InputRecording, LiveInput};
use super::rig::{InputCommand, InputRig, spawn_input};
use super::{InputForm, InputStatus, lines, next_mode};
use crate::media::worker::Rig;
use crate::preview::PreviewOutput;

#[path = "input/recording.rs"]
mod recording;

const MIXER: &str = "[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses]]\nname = \"SFX\"\nid = 2\n";
const DEVICE: &str = "test:microphone";
const BLOCK: usize = 480;

#[derive(Default)]
struct Script {
    permission: AudioInputPermission,
    answer: AudioInputPermission,
    asks: usize,
    opened: Vec<AudioInputOptions>,
    refuse_open: bool,
    capturing: bool,
    lost: Option<String>,
    stops: usize,
    stream: Option<AudioPcmStream>,
    diagnostics: AudioInputDiagnostics,
    take: recording::ScriptedTake,
}

#[derive(Clone)]
struct Microphone(Rc<RefCell<Script>>);

impl Microphone {
    /// Give the monitor constant samples, as a real microphone keeps giving
    /// them between blocks.
    fn speak(&self, level: f32) {
        if let Some(stream) = self.0.borrow_mut().stream.as_mut() {
            stream.write_interleaved(&[level; BLOCK]);
        }
    }
}

impl InputBackend for Microphone {
    fn permission(&self, _app: &App) -> AudioInputPermission {
        self.0.borrow().permission
    }

    fn request_permission(&mut self, _app: &mut App) -> Result<(), AudioError> {
        let mut script = self.0.borrow_mut();
        script.asks += 1;
        script.permission = script.answer;
        Ok(())
    }

    fn capabilities(&self) -> Result<AudioInputProcessingCapabilities, AudioError> {
        Ok(AudioInputProcessingCapabilities {
            echo_cancellation: true,
            noise_suppression: false,
            automatic_gain_control: false,
        })
    }

    fn inputs(&self) -> Result<Vec<AudioDeviceInfo>, AudioError> {
        Ok(vec![AudioDeviceInfo {
            id: DEVICE.to_owned(),
            backend: AudioBackend::CoreAudio,
            name: "Test Microphone".to_owned(),
            kind: AudioDeviceKind::Input,
            is_default: true,
            channels: Some(1),
            sample_rate: Some(48_000),
        }])
    }

    fn open(
        &mut self,
        _app: &mut App,
        options: &AudioInputOptions,
    ) -> Result<Box<dyn InputCapture>, AudioError> {
        let mut script = self.0.borrow_mut();
        script.opened.push(options.clone());
        if script.refuse_open {
            return Err(AudioError::InvalidParameter {
                name: "device",
                reason: "is busy",
            });
        }
        script.capturing = true;
        Ok(Box::new(self.clone()))
    }
}

impl InputCapture for Microphone {
    fn is_capturing(&self) -> bool {
        let script = self.0.borrow();
        script.capturing && script.lost.is_none()
    }

    fn is_suspended(&self) -> bool {
        false
    }

    fn format(&self) -> Option<AudioInputFormat> {
        Some(AudioInputFormat {
            buffering: Default::default(),
            device_id: DEVICE.to_owned(),
            device_name: "Test Microphone".to_owned(),
            device_sample_rate: 44_100,
            device_channels: 2,
            capture_sample_rate: 44_100,
            capture_channels: 1,
            sample_rate: 48_000,
            channels: 1,
        })
    }

    fn position(&self) -> AudioInputPosition {
        AudioInputPosition {
            captured: 960,
            consumed: 480,
            dsp_sample: 0,
        }
    }

    fn diagnostics(&self) -> AudioInputDiagnostics {
        self.0.borrow().diagnostics
    }

    fn processing_status(&self) -> Option<AudioInputProcessingStatus> {
        Some(AudioInputProcessingStatus {
            echo_cancellation: AudioInputProcessingState::Enabled,
            noise_suppression: AudioInputProcessingState::Disabled,
            automatic_gain_control: AudioInputProcessingState::Unknown,
        })
    }

    fn error(&self) -> Option<String> {
        self.0.borrow().lost.clone()
    }

    fn monitor(
        &mut self,
        audio: &mut AudioState,
        options: &AudioInputMonitorOptions,
    ) -> Result<VoiceId, AudioError> {
        self.stop_monitor(audio)?;
        let stream = audio.play_pcm_stream(AudioPcmStreamOptions {
            sample_rate: audio.clock_handle().sample_rate(),
            channels: 1,
            latency_ms: options.latency_ms,
            bus: options.bus,
            volume: options.volume,
            ..AudioPcmStreamOptions::default()
        })?;
        let voice = stream.voice();
        self.0.borrow_mut().stream = Some(stream);
        Ok(voice)
    }

    fn stop_monitor(&mut self, audio: &mut AudioState) -> Result<(), AudioError> {
        if let Some(stream) = self.0.borrow_mut().stream.take() {
            audio.stop(stream.voice(), Fade::NONE)?;
        }
        Ok(())
    }

    fn monitor_voice(&self) -> Option<VoiceId> {
        self.0.borrow().stream.as_ref().map(AudioPcmStream::voice)
    }

    fn record(
        &mut self,
        file: &std::path::Path,
        options: acacia_audio::AudioFileRecordingOptions,
    ) -> Result<Box<dyn InputRecording>, AudioError> {
        recording::record(self, file, options)
    }

    fn stop(&mut self) {
        let mut script = self.0.borrow_mut();
        script.capturing = false;
        script.stops += 1;
        script.stream = None;
    }
}

struct Bench {
    rig: InputRig,
    microphone: Microphone,
    playing: Arc<AtomicBool>,
}

fn bench(permission: AudioInputPermission) -> Bench {
    let microphone = Microphone(Rc::new(RefCell::new(Script {
        permission,
        ..Script::default()
    })));
    let playing = Arc::new(AtomicBool::new(false));
    let mut rig = InputRig::new(Box::new(microphone.clone()), playing.clone());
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
    fn start(&mut self, options: AudioInputOptions) {
        self.rig.handle(InputCommand::Start {
            options,
            output: PreviewOutput::Manual,
        });
    }

    fn bus(&self, path: &str) -> BusId {
        let status = self.rig.status();
        let found = status.buses.iter().find(|(_, name)| name == path);
        found.map(|(bus, _)| *bus).unwrap()
    }

    /// Monitor at `volume` on `bus` while the microphone speaks, and read what
    /// comes out of each bus.
    fn hear(&mut self, volume: f32, bus: BusId, other: BusId) -> (f32, f32) {
        let mixer = self.rig.app().world.resource_mut::<AudioMixer>();
        let options = AudioPcmOptions {
            capacity_frames: 96_000,
        };
        let mut on_bus = mixer.subscribe_pcm(bus, options).unwrap();
        let mut on_other = mixer.subscribe_pcm(other, options).unwrap();
        self.rig
            .handle(InputCommand::Monitor(AudioInputMonitorOptions {
                bus,
                volume,
                ..AudioInputMonitorOptions::default()
            }));
        assert_eq!(self.rig.status().message, "");
        let (mut last, mut loudest_elsewhere) = (0.0_f32, 0.0_f32);
        let mut read = vec![0.0; 96_000];
        for _ in 0..50 {
            self.microphone.speak(0.25);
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
    let mut bench = bench(AudioInputPermission::Granted);
    for _ in 0..3 {
        bench.rig.tick();
    }
    bench.rig.handle(InputCommand::Refresh {
        mixer: MIXER.to_owned(),
    });
    assert!(bench.microphone.0.borrow().opened.is_empty());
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
    assert_eq!(bench.microphone.0.borrow().opened, [options]);
    assert!(bench.rig.status().capture.is_some());
}

#[test]
fn a_denied_microphone_opens_nothing_and_says_what_to_do() {
    let mut bench = bench(AudioInputPermission::Denied);
    bench.start(AudioInputOptions::default());
    let status = bench.rig.status();
    assert!(bench.microphone.0.borrow().opened.is_empty());
    assert_eq!(status.capture, None);
    assert_eq!(status.permission, AudioInputPermission::Denied);
    assert!(status.message.contains("system settings"), "{status:?}");

    bench.microphone.0.borrow_mut().permission = AudioInputPermission::Granted;
    bench.start(AudioInputOptions::default());
    assert_eq!(bench.rig.status().message, "");
    assert!(bench.rig.status().capture.is_some());
}

#[test]
fn asking_for_the_microphone_is_answered_either_way() {
    let mut bench = bench(AudioInputPermission::Undetermined);
    bench.start(AudioInputOptions::default());
    assert!(bench.rig.status().message.contains("Ask"));
    assert_eq!(bench.microphone.0.borrow().asks, 0);

    bench.microphone.0.borrow_mut().answer = AudioInputPermission::Denied;
    bench.rig.handle(InputCommand::Ask);
    assert_eq!(bench.rig.status().permission, AudioInputPermission::Denied);
    bench.start(AudioInputOptions::default());
    assert!(bench.microphone.0.borrow().opened.is_empty());

    bench.microphone.0.borrow_mut().answer = AudioInputPermission::Granted;
    bench.rig.handle(InputCommand::Ask);
    bench.start(AudioInputOptions::default());
    assert_eq!(bench.microphone.0.borrow().asks, 2);
    assert!(bench.rig.status().capture.is_some());
}

#[test]
fn a_device_that_will_not_open_leaves_nothing_behind() {
    let mut bench = bench(AudioInputPermission::Granted);
    bench.microphone.0.borrow_mut().refuse_open = true;
    bench.start(AudioInputOptions::default());
    let status = bench.rig.status();
    assert_eq!(status.capture, None);
    assert!(status.message.contains("is busy"), "{status:?}");
}

#[test]
fn a_lost_device_ends_the_capture_and_says_why() {
    let mut bench = bench(AudioInputPermission::Granted);
    bench.start(AudioInputOptions::default());
    let master = bench.bus("Master");
    bench
        .rig
        .handle(InputCommand::Monitor(AudioInputMonitorOptions {
            bus: master,
            ..AudioInputMonitorOptions::default()
        }));
    let voice = bench.microphone.monitor_voice().unwrap();

    bench.microphone.0.borrow_mut().lost = Some("the cable came out".to_owned());
    bench.rig.tick();
    let status = bench.rig.status();
    assert_eq!(status.capture, None);
    assert!(status.message.contains("the cable came out"), "{status:?}");
    assert_eq!(bench.microphone.0.borrow().stops, 1);
    assert!(bench.microphone.monitor_voice().is_none());
    let audio = bench.rig.app().world.resource::<AudioState>();
    assert_eq!(audio.voice_state(voice), VoiceState::Inactive);
    drop(audio);

    bench.microphone.0.borrow_mut().lost = None;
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
    let voice = bench.microphone.monitor_voice().unwrap();
    for _ in 0..10 {
        bench.microphone.speak(0.25);
        bench.rig.render(BLOCK);
    }
    let state = |bench: &mut Bench| {
        let audio = bench.rig.app().world.resource::<AudioState>();
        audio.voice_state(voice)
    };
    assert_eq!(state(&mut bench), VoiceState::Playing);
    let capture = bench.rig.status().capture.unwrap();
    assert_eq!(capture.monitor.unwrap().voice, voice);

    bench.rig.handle(InputCommand::StopMonitor);
    bench.rig.render(BLOCK);
    assert_eq!(state(&mut bench), VoiceState::Inactive);
    let capture = bench.rig.status().capture.unwrap();
    assert_eq!(capture.monitor, None);
    assert_eq!(bench.microphone.0.borrow().stops, 0);

    bench.rig.handle(InputCommand::Monitor(options));
    assert!(bench.microphone.monitor_voice().is_some());
    bench.rig.handle(InputCommand::Stop);
    assert_eq!(bench.rig.status().capture, None);
    assert_eq!(bench.microphone.0.borrow().stops, 1);
    assert!(bench.microphone.monitor_voice().is_none());

    bench.start(AudioInputOptions::default());
    let script = bench.microphone.0.clone();
    drop(bench);
    assert_eq!(script.borrow().stops, 2);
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
    assert!(bench.microphone.0.borrow().opened.is_empty());
    assert!(bench.rig.status().message.contains("game"));

    bench.playing.store(false, Ordering::Release);
    bench.start(AudioInputOptions::default());
    assert!(bench.rig.status().capture.is_some());
    bench.playing.store(true, Ordering::Release);
    bench.rig.tick();
    assert_eq!(bench.rig.status().capture, None);
    assert_eq!(bench.microphone.0.borrow().stops, 1);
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

#[test]
fn the_window_text_shows_format_counters_and_support() {
    let mut bench = bench(AudioInputPermission::Granted);
    bench.start(AudioInputOptions::default());
    bench.microphone.0.borrow_mut().diagnostics = AudioInputDiagnostics {
        overflow_frames: 64,
        overflows: 2,
        monitor_overflow_frames: 5,
        monitor_underrun_frames: 7,
    };
    let music = bench.bus("Music");
    bench
        .rig
        .handle(InputCommand::Monitor(AudioInputMonitorOptions {
            bus: music,
            volume: 0.5,
            ..AudioInputMonitorOptions::default()
        }));
    let shown = lines(&bench.rig.status(), &InputForm::default(), "");
    let line = |name: &str| {
        let found = shown.iter().find(|(binding, _)| *binding == name);
        found.map(|(_, text)| text.as_str()).unwrap()
    };
    assert_eq!(line("input-permission"), "Microphone: allowed.");
    assert_eq!(line("input-device"), "Device: The default input.");
    assert!(line("input-state").starts_with("Capturing: 960 frames"));
    assert!(line("input-format").contains("Test Microphone: 44100 Hz, 2 channels"));
    assert!(line("input-format").contains("48000 Hz, 1 channels delivered"));
    assert!(line("input-counters").contains("Overflows: 2 (64 frames)"));
    assert!(line("input-counters").contains("5 frames over, 7 frames under"));
    assert!(line("input-processing").contains("echo cancellation supported"));
    assert!(line("input-processing").contains("noise suppression not supported"));
    assert!(line("input-processing").contains("Now: echo cancellation on"));
    assert_eq!(line("input-monitor"), "Monitoring on Music at 0.50.");

    let idle = lines(
        &InputStatus::default(),
        &InputForm::default(),
        "typed badly",
    );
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
fn the_form_means_the_runtime_defaults_until_it_is_filled_in() {
    let mut form = InputForm::default();
    assert_eq!(form.options().unwrap(), AudioInputOptions::default());
    assert_eq!(
        form.monitor(&[]).unwrap(),
        AudioInputMonitorOptions::default()
    );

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
        (BusId(0), "Master".to_owned()),
        (BusId(1), "Music".to_owned()),
    ];
    form.next_bus(&buses);
    form.next_bus(&buses);
    form.volume = "0.5".to_owned();
    form.monitor_latency = "40".to_owned();
    let monitor = form.monitor(&buses).unwrap();
    assert_eq!(monitor.bus, BusId(1));
    assert_eq!(monitor.volume, 0.5);
    assert_eq!(monitor.latency_ms, 40);
    assert!(form.monitor(&buses[..1]).unwrap_err().contains("Music"));
    form.next_bus(&buses);
    assert_eq!(form.bus, None);
}

#[test]
fn the_device_and_the_modes_go_round() {
    let inputs = Microphone(Rc::default()).inputs().unwrap();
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
    let playing = Arc::new(AtomicBool::new(false));
    let worker = spawn_input(|| Box::new(LiveInput), playing).unwrap();
    worker.send(InputCommand::Refresh {
        mixer: MIXER.to_owned(),
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while !worker.status().buses.iter().any(|(_, path)| path == "SFX") {
        assert!(Instant::now() < deadline, "{:?}", worker.status());
        sleep(Duration::from_millis(5));
    }
    assert_eq!(worker.status().capture, None);
    let stopping = Instant::now();
    drop(worker);
    assert!(stopping.elapsed() < Duration::from_secs(2));
}
