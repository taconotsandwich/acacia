use acacia_audio_core::AudioError;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::state::output::haptics::LEASE_SECONDS;
use acacia_audio_device::{Audio, AudioMixer, AudioState, HapticMotors};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_ecs::{Res, ResMut};
use acacia_loader::AssetLoaderPlugin;

use crate::{AudioInspection, AudioLiveContext, AudioLiveEdit, AudioPlugin};
use acacia_audio_analysis::AudioEnvelopeOptions;
use acacia_audio_core::{AudioBusId, AudioClip};
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};

#[derive(Debug, Clone, PartialEq)]
enum Call {
    Set {
        device: u32,
        low: f32,
        high: f32,
        lease: f32,
    },
    Stop(u32),
}

/// Records what reached it. It lives in a resource that only a system borrows,
/// so the mixer has no way to reach it.
#[derive(Default, Clone)]
struct FakeProvider {
    calls: Arc<Mutex<Vec<Call>>>,
}

impl acacia_ecs::Resource for FakeProvider {}

impl FakeProvider {
    fn take(&self) -> Vec<Call> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

impl HapticMotors for FakeProvider {
    fn set_haptics(&mut self, device: u32, low: f32, high: f32, lease: f32) {
        self.calls.lock().unwrap().push(Call::Set {
            device,
            low,
            high,
            lease,
        });
    }

    fn stop_haptics(&mut self, device: u32) {
        self.calls.lock().unwrap().push(Call::Stop(device));
    }
}

fn drive(
    state: Option<ResMut<'_, Audio>>,
    mixer: Option<Res<'_, AudioMixer>>,
    provider: Option<ResMut<'_, FakeProvider>>,
) {
    if let (Some(mut state), Some(mixer), Some(mut provider)) = (state, mixer, provider) {
        AudioState::of_mut(&mut state).drive_haptics(&mixer, &mut *provider);
    }
}

/// An app whose test system plays the part of the wiring a host crate adds.
fn app() -> (App, FakeProvider) {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings::default());
    app.add_plugin(AudioPlugin::without_output());
    let provider = FakeProvider::default();
    app.add_resource(provider.clone());
    app.add_system(acacia_ecs::Phase::LateUpdate, drive);
    (app, provider)
}

/// A mono voice at center pan reaches each side of a stereo mix at this gain.
const CENTER: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// A constant, so the envelope of the bus has one exact answer.
fn dc(level: f32) -> AudioClip {
    let frames = 48_000;
    let pcm = vec![level; frames];
    AudioClip::buffered(pcm.into(), 48_000, 1, frames as u64, 1.0)
}

/// Follows the signal exactly, so a level is known at every block.
fn instant() -> AudioEnvelopeOptions {
    AudioEnvelopeOptions {
        attack_ms: 0.0,
        release_ms: 0.0,
        ..Default::default()
    }
}

fn bus(app: &App, name: &str) -> AudioBusId {
    let mixer = app.world.resource::<AudioMixer>();
    mixer.find_bus(name).unwrap()
}

fn start(app: &mut App, name: &str, device: u32, low: f32, high: f32, envelope: &AudioEnvelopeOptions) {
    let resources = app.world.resources();
    let mut state_audio = resources.borrow_mut::<Audio>().unwrap();
    let state = AudioState::of_mut(&mut state_audio);
    let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
    state
        .start_haptic_bus(&mut mixer, name, device, low, high, envelope)
        .unwrap();
}

fn play(app: &mut App, name: &str, level: f32, volume: f32) -> acacia_audio_core::AudioVoiceId {
    let bus = bus(app, name);
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &dc(level),
            &AudioPlayOptions {
                bus,
                volume,
                looping: true,
                ..Default::default()
            },
        )
        .unwrap()
}

/// Run a frame so commands queue, render, and run a frame so the drive sees it.
fn step(app: &mut App, frames: usize) -> Vec<f32> {
    app.run_once();
    let rendered = AudioState::of(&app.world.resource::<Audio>()).render(frames).unwrap();
    app.run_once();
    rendered
}

fn last_set(calls: &[Call]) -> (u32, f32, f32, f32) {
    calls
        .iter()
        .rev()
        .find_map(|call| match call {
            Call::Set {
                device,
                low,
                high,
                lease,
            } => Some((*device, *low, *high, *lease)),
            Call::Stop(_) => None,
        })
        .unwrap_or_else(|| panic!("no motion in {calls:?}"))
}

#[test]
fn a_known_bus_level_reaches_the_provider_scaled_by_each_gain() {
    let (mut app, provider) = app();
    start(&mut app, "Music", 7, 1.0, 0.5, &instant());
    play(&mut app, "Music", 0.5, 1.0);
    let known = 0.5 * CENTER;
    let rendered = step(&mut app, 4_096);
    assert!((rendered[rendered.len() - 1] - known).abs() < 1e-4);
    let (device, low, high, lease) = last_set(&provider.take());
    assert_eq!(device, 7);
    assert!((low - known).abs() < 1e-4, "{low}");
    assert!((high - known * 0.5).abs() < 1e-4, "{high}");
    assert_eq!(lease, LEASE_SECONDS);
}

#[test]
fn another_level_moves_the_motors_and_a_big_gain_clamps() {
    for (level, gain, expected) in [
        (0.25, 1.0, 0.25 * CENTER),
        (0.75, 1.0, 0.75 * CENTER),
        (0.25, 2.0, 0.5 * CENTER),
        (0.5, 4.0, 1.0),
    ] {
        let (mut app, provider) = app();
        start(&mut app, "Music", 1, gain, gain, &instant());
        play(&mut app, "Music", level, 1.0);
        step(&mut app, 4_096);
        let (_, low, high, _) = last_set(&provider.take());
        assert!((low - expected).abs() < 1e-4, "{level} {gain}: {low}");
        assert!((high - expected).abs() < 1e-4, "{level} {gain}: {high}");
    }
}

/// The tap is post-fader, so a bus at half volume moves the motors half as hard.
#[test]
fn the_bus_fader_moves_the_level_with_it() {
    let (mut app, provider) = app();
    start(&mut app, "Music", 1, 1.0, 1.0, &instant());
    play(&mut app, "Music", 0.8, 1.0);
    step(&mut app, 4_096);
    let (_, low, ..) = last_set(&provider.take());
    assert!((low - 0.8 * CENTER).abs() < 1e-4, "{low}");

    let music = bus(&app, "Music");
    {
        let mut mixer = app.world.resource_mut::<AudioMixer>();
        mixer
            .set_bus_volume(music, 0.5, acacia_audio_clock::AudioFade::default())
            .unwrap();
    }
    step(&mut app, 48_000);
    let (_, low, ..) = last_set(&provider.take());
    assert!((low - 0.4 * CENTER).abs() < 1e-3, "{low}");
}

#[test]
fn silence_stops_the_device_once_and_a_new_sound_moves_it_again() {
    let (mut app, provider) = app();
    start(&mut app, "Music", 3, 1.0, 1.0, &instant());
    let voice = play(&mut app, "Music", 0.5, 1.0);
    step(&mut app, 4_096);
    assert!(provider.take().iter().any(|call| matches!(call, Call::Set { .. })));

    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .stop(voice, acacia_audio_clock::AudioFade::default())
        .unwrap();
    step(&mut app, 4_096);
    step(&mut app, 4_096);
    let calls = provider.take();
    assert_eq!(
        calls.iter().filter(|call| **call == Call::Stop(3)).count(),
        1,
        "{calls:?}"
    );
    assert_eq!(calls.last(), Some(&Call::Stop(3)), "{calls:?}");

    step(&mut app, 4_096);
    assert_eq!(provider.take(), []);

    play(&mut app, "Music", 0.5, 1.0);
    step(&mut app, 4_096);
    let (_, low, ..) = last_set(&provider.take());
    assert!((low - 0.5 * CENTER).abs() < 1e-4, "{low}");
}

/// Without a new analyzer block there is no new lease, so a stalled mix lets the
/// device run out instead of keeping it moving forever.
#[test]
fn a_stalled_mix_renews_nothing() {
    let (mut app, provider) = app();
    start(&mut app, "Music", 1, 1.0, 1.0, &instant());
    play(&mut app, "Music", 0.5, 1.0);
    step(&mut app, 4_096);
    assert!(!provider.take().is_empty());
    app.run_once();
    app.run_once();
    assert_eq!(provider.take(), []);
}

#[test]
fn stopping_a_row_stops_its_device_and_only_what_it_started() {
    let (mut app, provider) = app();
    start(&mut app, "Music", 1, 1.0, 1.0, &instant());
    play(&mut app, "Music", 0.5, 1.0);
    step(&mut app, 4_096);
    provider.take();
    let music = bus(&app, "Music");
    {
        let resources = app.world.resources();
        let mut state_audio = resources.borrow_mut::<Audio>().unwrap();
        let state = AudioState::of_mut(&mut state_audio);
        let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
        assert!(mixer.envelope_running(music));
        assert!(state.stop_haptic_bus(&mut mixer, "Music").unwrap());
        assert!(!state.stop_haptic_bus(&mut mixer, "Music").unwrap());
        assert!(!mixer.envelope_running(music));
    }
    app.run_once();
    assert_eq!(provider.take(), [Call::Stop(1)]);

    // A meter's envelope is the meter's to stop.
    {
        let resources = app.world.resources();
        let mut state_audio = resources.borrow_mut::<Audio>().unwrap();
        let state = AudioState::of_mut(&mut state_audio);
        let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
        mixer.start_envelope(music, &instant()).unwrap();
        state
            .start_haptic_bus(&mut mixer, "Music", 1, 1.0, 1.0, &instant())
            .unwrap();
        assert!(state.stop_haptic_bus(&mut mixer, "Music").unwrap());
        assert!(mixer.envelope_running(music));
    }
}

#[test]
fn a_bad_row_is_refused() {
    let (app, _provider) = app();
    let resources = app.world.resources();
    let mut state_audio = resources.borrow_mut::<Audio>().unwrap();
    let state = AudioState::of_mut(&mut state_audio);
    let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
    let envelope = instant();
    let mut try_start = |bus: &str, device: u32, low: f32, high: f32| {
        state.start_haptic_bus(&mut mixer, bus, device, low, high, &envelope)
    };
    assert!(try_start("Nowhere", 1, 1.0, 1.0).is_err());
    assert!(try_start("Music", 1, f32::NAN, 1.0).is_err());
    assert!(try_start("Music", 1, 1.0, -1.0).is_err());
    try_start("Music", 1, 1.0, 1.0).unwrap();
    assert!(try_start("Music", 2, 1.0, 1.0).is_err());
    assert!(try_start("UI", 1, 1.0, 1.0).is_err());
    try_start("UI", 2, 1.0, 1.0).unwrap();
}

#[test]
fn inspection_and_live_edits_reach_a_haptic_bus() {
    fn apply(app: &mut App, edit: &str) -> Result<(), AudioError> {
        let edit: AudioLiveEdit = serde_json::from_str(&format!(r#"{{"operation":"output","edit":{edit}}}"#)).unwrap();
        let resources = app.world.resources();
        let mut audio_audio = resources.borrow_mut::<Audio>().unwrap();
        let audio = AudioState::of_mut(&mut audio_audio);
        let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
        edit.apply(&mut AudioLiveContext {
            audio,
            mixer: &mut mixer,
            events: None,
            beat: None,
            input: None,
            processors: None,
            capture: None,
        })
        .map(|_| ())
    }
    fn inspect(app: &App) -> AudioInspection {
        AudioInspection::capture(
            AudioState::of(&app.world.resource::<Audio>()),
            &app.world.resource::<AudioMixer>(),
            None,
            None,
        )
    }
    let (mut app, provider) = app();
    assert!(inspect(&app).output.is_none());
    apply(
        &mut app,
        r#"{"operation":"start_haptic","bus":"Music","device":7,"low_gain":1.0,"high_gain":0.5,"envelope":{"attack_ms":0.0,"release_ms":0.0,"hop_size":256,"mode":"Peak"}}"#,
    )
    .unwrap();
    play(&mut app, "Music", 0.5, 1.0);
    step(&mut app, 4_096);
    let row = inspect(&app).output.unwrap().haptics.remove(0);
    assert_eq!(row.bus, "Music");
    assert_eq!(row.device, 7);
    assert_eq!((row.low_gain, row.high_gain), (1.0, 0.5));
    assert!((row.level - 0.5 * CENTER).abs() < 1e-4, "{}", row.level);
    assert!(!provider.take().is_empty());
    // Undo: a row read back starts again exactly as it was, envelope included.
    let saved = AudioEnvelopeOptions {
        attack_ms: 0.0,
        release_ms: 0.0,
        hop_size: 256,
        mode: row.envelope.mode,
    };
    assert_eq!(row.envelope, saved);
    apply(&mut app, r#"{"operation":"stop_haptic","bus":"Music"}"#).unwrap();
    assert!(inspect(&app).output.is_none());
    let restore = serde_json::json!({
        "operation": "start_haptic",
        "bus": row.bus,
        "device": row.device,
        "low_gain": row.low_gain,
        "high_gain": row.high_gain,
        "envelope": row.envelope,
    });
    apply(&mut app, &restore.to_string()).unwrap();
    let restored = inspect(&app).output.unwrap().haptics.remove(0);
    assert_eq!(restored.bus, row.bus);
    assert_eq!(restored.device, row.device);
    assert_eq!((restored.low_gain, restored.high_gain), (row.low_gain, row.high_gain));
    assert_eq!(restored.envelope, row.envelope);
    app.run_once();
    assert_eq!(provider.take(), [Call::Stop(7)]);
    // A row with no envelope settings takes the defaults, and a bad one is refused.
    apply(
        &mut app,
        r#"{"operation":"start_haptic","bus":"UI","device":8,"low_gain":1.0,"high_gain":1.0}"#,
    )
    .unwrap();
    assert!(
        apply(
            &mut app,
            r#"{"operation":"start_haptic","bus":"SFX","device":8,"low_gain":1.0,"high_gain":1.0}"#,
        )
        .is_err()
    );
    apply(&mut app, r#"{"operation":"stop_haptic","bus":"UI"}"#).unwrap();
    apply(&mut app, r#"{"operation":"stop_haptic","bus":"Music"}"#).unwrap();
    assert!(inspect(&app).output.is_none());
    assert!(apply(&mut app, r#"{"operation":"stop_haptic","bus":"Music"}"#).is_err());
    app.run_once();
    assert_eq!(provider.take(), [Call::Stop(8), Call::Stop(7)]);
}
