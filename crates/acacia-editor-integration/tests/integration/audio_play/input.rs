//! Haptics in the app Play builds. Nothing here installs the system that drives
//! them, so what moves the pad is the setup Play gives a project with audio and
//! input on.

// Input reaches a play session only through the input package editor.
extern crate acacia_input_editor;

use acacia_audio::engine::AudioClipInternal;
use std::sync::{Arc, Mutex};

use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;

use super::{enter, output_turn, write_manifest};

use acacia_audio::engine::{AudioMixerInternal as _, AudioState};
use acacia_audio::{Audio, AudioClip, AudioEnvelopeOptions, AudioMixer, AudioOutputMode, AudioPlayOptions};
use acacia_input::control_path::InputDeviceId;
use acacia_input::engine::InputState;
use acacia_input::provider::{InputDeviceDescription, RawInputEvent};
use acacia_input::raw::TextInputEvent;
use acacia_input::{ControlPathInterner, Input, InputProvider};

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
        _controls: &mut ControlPathInterner,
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

/// The process keeps the audio runtime of an earlier session, which the file
/// does not move, so the test asks for the render it reads by hand.
fn render_by_hand(backend: &mut RuntimePlayBackend) {
    let audio = |backend: &mut RuntimePlayBackend| {
        let world = backend.session_world().unwrap();
        let audio = world.resource::<Audio>();
        let state = AudioState::of(&audio);
        (state.output_mode(), state.output_mode_pending())
    };
    if audio(backend).0 != Some(AudioOutputMode::Manual) {
        AudioState::of_mut(&mut backend.session_world_mut().unwrap().resource_mut::<Audio>())
            .set_output_mode(AudioOutputMode::Manual)
            .unwrap();
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while audio(backend).1 {
        assert!(std::time::Instant::now() < deadline, "never went manual");
        backend.step(1).unwrap();
    }
    assert_eq!(audio(backend).0, Some(AudioOutputMode::Manual));
}

#[test]
fn play_moves_a_pad_with_a_bus_envelope_and_stopping_the_bus_stops_it() {
    crate::initialize_editor_registry();
    let _turn = output_turn();
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), &["acacia-audio", "acacia-input"], "");
    let mixer = project.path().join("settings/project/audio_mixer.acaciadata");
    std::fs::create_dir_all(mixer.parent().unwrap()).unwrap();
    std::fs::write(mixer, "output_mode = \"manual\"\n").unwrap();
    let mut backend = RuntimePlayBackend::new(&["acacia-audio"]);
    enter(&mut backend, project.path()).unwrap();
    render_by_hand(&mut backend);
    let pad = FakePad::new();
    {
        let world = backend.session_world_mut().unwrap();
        InputState::of_mut(&mut world.resource_mut::<Input>()).add_provider(Box::new(pad.clone()));
        let instant = AudioEnvelopeOptions {
            attack_ms: 0.0,
            release_ms: 0.0,
            ..Default::default()
        };
        let resources = world.resources();
        let mut audio = resources.borrow_mut::<Audio>().unwrap();
        let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
        let state = AudioState::of_mut(&mut audio);
        state
            .start_haptic_bus(&mut mixer, "Music", PAD, 1.0, 0.5, &instant)
            .unwrap();
        let bus = mixer.find_bus("Music").unwrap();
        let frames = 48_000;
        let clip = AudioClip::buffered(vec![0.5; frames].into(), 48_000, 1, frames as u64, 1.0);
        state
            .play(
                &clip,
                &AudioPlayOptions {
                    bus,
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
    }
    backend.step(1).unwrap();
    assert_eq!(pad.take(), [], "nothing rendered yet");

    let world = backend.session_world().unwrap();
    AudioState::of(&world.resource::<Audio>()).render(4_096).unwrap();
    backend.step(1).unwrap();
    let known = 0.5 * CENTER;
    let calls = pad.take();
    let [Call::Set { device, low, high }] = calls[..] else {
        panic!("one update a frame, got {calls:?}");
    };
    assert_eq!(device, PAD);
    assert!((low - known).abs() < 1e-4, "{low} != {known}");
    assert!((high - known * 0.5).abs() < 1e-4, "{high} != {}", known * 0.5);

    {
        let resources = backend.session_world().unwrap().resources();
        let mut audio = resources.borrow_mut::<Audio>().unwrap();
        let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
        assert!(
            AudioState::of_mut(&mut audio)
                .stop_haptic_bus(&mut mixer, "Music")
                .unwrap()
        );
    }
    backend.step(1).unwrap();
    assert_eq!(pad.take(), [Call::Stop(PAD)]);
    backend.exit().unwrap();
}
