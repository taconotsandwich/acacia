use acacia_audio::engine::AudioClipInternal;
use std::sync::{Arc, Mutex};

use acacia_app::{App, MinimalPlugins};
use acacia_audio::engine::{AudioMixerInternal as _, AudioState};
use acacia_audio::{
    Audio, AudioClip, AudioEnvelopeOptions, AudioMixer, AudioMixerSettings, AudioOutputMode, AudioPlayOptions,
};
use acacia_input::control_path::InputDeviceId;
use acacia_input::engine::InputState;
use acacia_input::provider::{InputDeviceDescription, RawInputEvent};
use acacia_input::raw::TextInputEvent;
use acacia_input::{Input, InputProvider};

use crate::RuntimeConfig;
use crate::plugins::base::{add_platform_plugins_before_gpu, start_audio_output};

const PAD: u32 = 7;
/// A mono voice at center pan reaches each side of a stereo mix at this gain.
const CENTER: f32 = std::f32::consts::FRAC_1_SQRT_2;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Call {
    Set { device: u32, low: f32, high: f32 },
    Stop(u32),
}

/// A pad the registry routes to by its device id. The calls outlive the handover
/// of the provider to the input resource.
#[derive(Clone)]
struct FakePad {
    calls: Arc<Mutex<Vec<Call>>>,
    devices: Vec<InputDeviceDescription>,
}

impl FakePad {
    fn new() -> Self {
        Self {
            calls: Arc::default(),
            devices: vec![InputDeviceDescription {
                id: InputDeviceId(PAD),
                layout: "Gamepad".into(),
                name: "Fake pad".to_owned(),
                platform_user: None,
                controls: Vec::new(),
            }],
        }
    }

    fn take(&self) -> Vec<Call> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

impl InputProvider for FakePad {
    fn poll(
        &mut self,
        _events: &mut Vec<RawInputEvent>,
        _text: &mut Vec<TextInputEvent>,
        _controls: &mut acacia_input::ControlPathInterner,
    ) {
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    fn set_haptics(&mut self, device: InputDeviceId, low: f32, high: f32, _duration: f32) {
        self.calls.lock().unwrap().push(Call::Set {
            device: device.0,
            low,
            high,
        });
    }

    fn stop_haptics(&mut self, device: InputDeviceId) {
        self.calls.lock().unwrap().push(Call::Stop(device.0));
    }
}

/// The player's two install steps, with the one setting a machine with no audio
/// device needs in between: the settings load there, before the output starts.
fn boot() -> (App, FakePad) {
    let config = RuntimeConfig {
        engine_packages: ["acacia-core", "acacia-input", "acacia-audio"]
            .map(str::to_owned)
            .to_vec(),
        ..RuntimeConfig::default()
    };
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    add_platform_plugins_before_gpu(&mut app, &config);
    app.world.resource_mut::<AudioMixerSettings>().output_mode = AudioOutputMode::Manual;
    start_audio_output(&mut app, &config);
    let pad = FakePad::new();
    InputState::of_mut(&mut app.world.resource_mut::<Input>()).add_provider(Box::new(pad.clone()));
    (app, pad)
}

fn assert_moved(calls: &[Call], low: f32, high: f32) {
    let [
        Call::Set {
            device,
            low: actual_low,
            high: actual_high,
        },
    ] = calls
    else {
        panic!("one update a frame, got {calls:?}");
    };
    assert_eq!(*device, PAD);
    assert!((actual_low - low).abs() < 1e-4, "{actual_low} != {low}");
    assert!((actual_high - high).abs() < 1e-4, "{actual_high} != {high}");
}

#[test]
fn a_bus_envelope_moves_a_device_and_stopping_the_bus_stops_it() {
    let (mut app, pad) = boot();
    let instant = AudioEnvelopeOptions {
        attack_ms: 0.0,
        release_ms: 0.0,
        ..Default::default()
    };
    {
        let resources = app.world.resources();
        let mut audio = resources.borrow_mut::<Audio>().unwrap();
        let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
        AudioState::of_mut(&mut audio)
            .start_haptic_bus(&mut mixer, "Music", PAD, 1.0, 0.5, &instant)
            .unwrap();
    }
    let bus = app.world.resource::<AudioMixer>().find_bus("Music").unwrap();
    let frames = 48_000;
    let clip = AudioClip::buffered(vec![0.5; frames].into(), 48_000, 1, frames as u64, 1.0);
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &clip,
            &AudioPlayOptions {
                bus,
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    app.run_once();
    assert_eq!(pad.take(), [], "nothing rendered yet");

    let known = 0.5 * CENTER;
    let rendered = AudioState::of(&app.world.resource::<Audio>()).render(4_096).unwrap();
    assert!((rendered[rendered.len() - 1] - known).abs() < 1e-4);
    app.run_once();
    assert_moved(&pad.take(), known, known * 0.5);

    // Many blocks between two frames are still one update.
    for _ in 0..8 {
        AudioState::of(&app.world.resource::<Audio>()).render(256).unwrap();
    }
    app.run_once();
    assert_moved(&pad.take(), known, known * 0.5);

    // A frame without a new block has nothing new to say.
    app.run_once();
    assert_eq!(pad.take(), []);

    {
        let resources = app.world.resources();
        let mut audio = resources.borrow_mut::<Audio>().unwrap();
        let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
        assert!(
            AudioState::of_mut(&mut audio)
                .stop_haptic_bus(&mut mixer, "Music")
                .unwrap()
        );
    }
    app.run_once();
    assert_eq!(pad.take(), [Call::Stop(PAD)]);
    app.shutdown().expect("audio and input shutdown");
}

#[test]
fn a_headless_player_mixes_its_sound_and_opens_no_output() {
    let config = RuntimeConfig {
        engine_packages: ["acacia-core", "acacia-audio"].map(str::to_owned).to_vec(),
        output: crate::PlayerOutput::Headless,
        ..RuntimeConfig::default()
    };
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    add_platform_plugins_before_gpu(&mut app, &config);
    assert_eq!(
        app.world.resource::<AudioMixerSettings>().output_mode,
        AudioOutputMode::Realtime,
        "the project itself asks for an output"
    );
    start_audio_output(&mut app, &config);
    app.run_once();
    app.update();

    {
        let audio = app.world.resource::<Audio>();
        let state = AudioState::of(&audio);
        assert_eq!(state.output_mode(), Some(AudioOutputMode::Manual));
        assert!(state.output_format().is_none());
        assert_eq!(state.output_error(), None);
    }
    app.shutdown().expect("audio shutdown");
}
