//! The rows a person typed, in an engine booted as a game boots: the plugin
//! registers the mixer's settings, the project's file loads, and the plugin opens
//! the output with what it holds. The output is the test's to read in place of a
//! device, and the motors are a stand-in, as no test host has any.

use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::AudioMixerInternal as _;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use std::f32::consts::FRAC_1_SQRT_2;
use std::path::Path;

use acacia_app::App;
use acacia_audio::{
    AmbisonicOrder, Audio, AudioClip, AudioMixer, AudioMixerSettings, AudioOutputMode, AudioPlacement,
    AudioPlayOptions, AudioPlugin, AudioPriority, AudioSpeakerLayout, AudioVoiceId, HapticMotors, HrtfSpatializer,
    engine::AudioState,
};
use acacia_loader::AssetLoaderPlugin;
use glam::Vec3;

use super::*;

const SECONDS: usize = 48_000;
const BLOCK: usize = 256;

fn booted(project: &Path) -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    acacia_app::load_authored_runtime_settings(
        &mut app.world,
        project,
        |_| true,
        acacia_app::UnownedProjectSettings::Reject,
    )
    .unwrap_or_else(|report| panic!("{}", report.summary()));
    app.world.resource_mut::<AudioMixerSettings>().output_mode = AudioOutputMode::Manual;
    app.add_plugin(AudioPlugin);
    app
}

/// A constant, so what a bus holds has one exact answer at any instant.
fn dc(level: f32) -> AudioClip {
    AudioClip::buffered(vec![level; SECONDS].into(), 48_000, 1, SECONDS as u64, 1.0)
}

fn bus_of(app: &App, name: &str) -> acacia_audio::AudioBusId {
    let mixer = app.world.resource::<AudioMixer>();
    mixer
        .find_bus(name)
        .unwrap_or_else(|| panic!("the booted mix has no bus {name}"))
}

fn play_on(app: &mut App, bus: &str, level: f32) -> AudioVoiceId {
    let bus = bus_of(app, bus);
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &dc(level),
            &AudioPlayOptions {
                bus,
                looping: true,
                ..Default::default()
            },
        )
        .unwrap()
}

fn render(app: &App, frames: usize) -> Vec<f32> {
    AudioState::of(&app.world.resource::<Audio>()).render(frames).unwrap()
}

fn assert_near(actual: f32, expected: f32, what: &str) {
    assert!((actual - expected).abs() < 1e-3, "{what}: {actual} != {expected}");
}

fn read(app: &App, name: &str) -> Vec<f32> {
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert_eq!(audio.secondary_output_error(name), None, "{name}");
    let mut output = vec![0.0; BLOCK * 8 * 2];
    let frames = audio.read_secondary_output(name, &mut output).unwrap();
    output.truncate(frames * 2);
    output
}

/// A secondary output carries its bus and no other, at the volume its row says,
/// and leaves the main mix alone.
fn secondaries_hear_their_buses(project: &Path) {
    let mut app = booted(project);
    {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let mut names: Vec<&str> = audio.secondary_output_names().collect();
        names.sort_unstable();
        assert_eq!(names, ["Desk", "Monitor"]);
        let monitor = audio.secondary_output_config("Monitor").unwrap();
        assert_eq!((monitor.bus.as_str(), monitor.volume_db), ("Music", -3.0));
    }
    play_on(&mut app, "Music", 0.5);
    play_on(&mut app, "Master", 0.25);
    app.run_once();
    let down = 10f32.powf(-3.0 / 20.0);
    let (mut main, mut monitor, mut desk) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..8 {
        main = render(&app, BLOCK);
        monitor = read(&app, "Monitor");
        desk = read(&app, "Desk");
    }
    let whole = 0.75 * FRAC_1_SQRT_2;
    assert_near(*main.last().unwrap(), whole, "the main mix");
    assert_near(
        *monitor.last().expect("Monitor renders nothing"),
        0.5 * FRAC_1_SQRT_2 * down,
        "Monitor on Music at -3 dB",
    );
    assert_near(*desk.last().expect("Desk renders nothing"), whole, "Desk on Master");
}

#[derive(Debug)]
struct Marked([f32; 2]);

impl HrtfSpatializer for Marked {
    fn set_direction(&mut self, _azimuth: f32, _elevation: f32) {}

    fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        [input[0] * self.0[0], input[1] * self.0[1]]
    }

    fn reset(&mut self) {}

    fn tail_frames(&self) -> usize {
        0
    }
}

/// The three placed voices: their levels, priorities and places.
const PLACED: [(f32, AudioPriority, [f32; 3]); 3] = [
    (0.25, AudioPriority::new(10), [-2.0, 0.0, 1.0]),
    (0.5, AudioPriority::new(200), [2.0, 0.0, 1.0]),
    (0.125, AudioPriority::new(100), [0.5, 1.0, -1.0]),
];

/// A booted engine whose default spatializer is marked, so the samples say which
/// voice took which path.
fn marked(project: &Path) -> App {
    let mut app = booted(project);
    let mut audio = app.world.resource_mut::<Audio>();
    let audio = AudioState::of_mut(&mut audio);
    audio
        .register_spatializer("marked", |_| Ok(Box::new(Marked([0.2, 0.7]))))
        .unwrap();
    audio
        .set_default_spatializer(Some(&acacia_audio::AudioSpatializer::new("marked")))
        .unwrap();
    app
}

fn place(app: &mut App, voice: usize, spatializer: Option<&str>) -> AudioVoiceId {
    let (level, priority, [x, y, z]) = PLACED[voice];
    let bus = bus_of(app, "Stems");
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &dc(level),
            &AudioPlayOptions {
                bus,
                looping: true,
                priority,
                spatializer: spatializer.map(acacia_audio::AudioSpatializer::new),
                placement: Some(AudioPlacement::At3D(Vector3::new(x, y, z))),
                ..Default::default()
            },
        )
        .unwrap()
}

fn mix_of(mut app: App) -> Vec<f32> {
    app.run_once();
    render(&app, BLOCK * 8)
}

/// One voice alone on the path the test says it should have taken.
fn solo(project: &Path, voice: usize, spatializer: Option<&str>) -> Vec<f32> {
    let mut app = marked(project);
    place(&mut app, voice, spatializer);
    mix_of(app)
}

/// The row's budget keeps the voices of highest priority, and the rest fold to the
/// fallback the row names.
fn objects_keep_their_budget(project: &Path) {
    let mut app = marked(project);
    let ids = [0, 1, 2].map(|voice| place(&mut app, voice, None));
    app.run_once();
    {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let row = audio.audio_object_config().expect("the objects row");
        assert_eq!((row.bus.as_str(), row.max_objects), ("Stems", 2));
        assert_eq!(audio.audio_objects_error(), None);
        assert_eq!(audio.audio_objects(), [ids[1], ids[2]]);
        assert_eq!(audio.folded_audio_objects().collect::<Vec<_>>(), [ids[0]]);
    }
    let mix = render(&app, BLOCK * 8);
    let parts = [
        solo(project, 0, Some("panning")),
        solo(project, 1, None),
        solo(project, 2, None),
    ];
    let unfolded = solo(project, 0, None);
    assert!(
        parts[0]
            .iter()
            .zip(&unfolded)
            .any(|(folded, marked)| (folded - marked).abs() > 0.01),
        "the fallback must be audible to prove anything"
    );
    for (at, value) in mix.iter().enumerate() {
        let expected: f32 = parts.iter().map(|part| part[at]).sum();
        assert!(
            (value - expected).abs() < 1e-3,
            "the folded mix at {at}: {value} != {expected}"
        );
    }
}

/// What reached the motors, newest last.
#[derive(Default)]
struct Motors(Vec<(u32, f32, f32)>);

impl HapticMotors for Motors {
    fn set_haptics(&mut self, device: u32, low: f32, high: f32, _lease: f32) {
        self.0.push((device, low, high));
    }

    fn stop_haptics(&mut self, _device: u32) {}
}

/// A haptic bus moves the device its row names, by the gains its row names, with
/// what its bus holds.
fn motors_follow_their_buses(project: &Path) {
    let mut app = booted(project);
    {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let (device, _, low, high) = audio.haptic_bus("Music").expect("the Music row");
        assert_eq!((device, low, high), (1, 0.5, 1.5));
        let envelope = audio.haptic_bus_envelope("Music").unwrap();
        assert_eq!((envelope.attack_ms, envelope.release_ms), (5.0, 50.0));
        let (device, _, low, high) = audio.haptic_bus("Master").expect("the Master row");
        assert_eq!((device, low, high), (2, 1.0, 1.0));
    }
    play_on(&mut app, "Music", 0.5);
    app.run_once();
    render(&app, 8_192);
    app.run_once();
    let mut motors = Motors::default();
    {
        let resources = app.world.resources();
        let mut state_audio = resources.borrow_mut::<Audio>().unwrap();
        let state = AudioState::of_mut(&mut state_audio);
        let mixer = resources.borrow::<AudioMixer>().unwrap();
        state.drive_haptics(&mixer, &mut motors);
    }
    let known = 0.5 * FRAC_1_SQRT_2;
    let moved = |device: u32| {
        motors
            .0
            .iter()
            .rev()
            .find(|(moved, _, _)| *moved == device)
            .unwrap_or_else(|| panic!("device {device} never moved: {:?}", motors.0))
    };
    let (_, low, high) = moved(1);
    assert_near(*low, known * 0.5, "the low motor of device 1");
    assert_near(*high, known * 1.5, "the high motor of device 1");
    let (_, low, high) = moved(2);
    assert_near(*low, known, "the low motor of device 2");
    assert_near(*high, known, "the high motor of device 2");
}

fn field() -> AmbisonicOrder {
    AmbisonicOrder::new(3).unwrap()
}

fn direction() -> Vec3 {
    Vec3::new(1.0, 1.0, 0.0)
}

/// The left channel's share of a third-order field under the decoder of `order`.
fn expected_share(order: AmbisonicOrder) -> f32 {
    let encoded = order.encoding_matrix(direction().to_script()).unwrap();
    let decoder = order.decoding_matrix(&AudioSpeakerLayout::stereo()).unwrap();
    let energy = |output| {
        let gain: f32 = (0..decoder.input_channels())
            .map(|input| decoder.get_gain(output, input).unwrap() * encoded.get_gain(input, 0).unwrap())
            .sum();
        gain * gain
    };
    energy(0) / (energy(0) + energy(1))
}

/// Play a third-order field through the booted mix, and the left channel's share.
fn played_share(project: &Path) -> f32 {
    let mut app = booted(project);
    let encoder = field().encoding_matrix(direction().to_script()).unwrap();
    let channels = usize::from(field().channel_count());
    let frames = BLOCK * 16;
    let mut pcm = Vec::with_capacity(frames * channels);
    for _ in 0..frames {
        pcm.extend((0..channels).map(|channel| 0.25 * encoder.get_gain(channel, 0).unwrap()));
    }
    let clip = AudioClip::buffered(
        pcm.into(),
        48_000,
        field().channel_count(),
        frames as u64,
        frames as f64 / 48_000.0,
    );
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play_soundfield(&clip, field(), &AudioPlayOptions::default())
        .unwrap();
    let mut block = Vec::new();
    for _ in 0..8 {
        block = render(&app, BLOCK);
    }
    let energy = |channel: usize| -> f32 {
        block
            .iter()
            .skip(channel)
            .step_by(2)
            .map(|sample| sample * sample)
            .sum()
    };
    energy(0) / (energy(0) + energy(1))
}

#[test]
fn rows_typed_here_open_when_a_game_boots_and_do_what_their_lines_say() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(MIXER_WINDOW, |_| {});
    editor.open_panel(ROWS);
    settle_on(&mut editor, ROWS, "Ambisonic order 1");
    settle_on(&mut editor, CHECK, TAKEN);

    set_secondary(&mut editor);
    set_inputs(
        &mut editor,
        &[
            (SECONDARY_NAME, "Desk"),
            (SECONDARY_BUS, "Master"),
            (SECONDARY_VOLUME, "0"),
        ],
    );
    editor.click(SECONDARY_SET);
    settle_in(&mut editor, ROWS, "Secondary output Desk on Master");
    set_inputs(
        &mut editor,
        &[
            (OBJECTS_BUS, "Stems"),
            (OBJECTS_MAX, "2"),
            (OBJECTS_FALLBACK, "panning"),
        ],
    );
    editor.click(OBJECTS_SET);
    settle_in(&mut editor, ROWS, "Audio objects on Stems: up to 2, then panning");
    set_haptic(&mut editor);
    set_inputs(
        &mut editor,
        &[
            (HAPTIC_BUS, "Master"),
            (HAPTIC_DEVICE, "2"),
            (HAPTIC_LOW, "1"),
            (HAPTIC_HIGH, "1"),
        ],
    );
    editor.click(HAPTIC_SET);
    settle_in(&mut editor, ROWS, "Haptic bus Master: device 2");
    settle_on(&mut editor, CHECK, TAKEN);

    let project = editor.project.clone();
    secondaries_hear_their_buses(project.path());
    objects_keep_their_budget(project.path());
    motors_follow_their_buses(project.path());

    // The order row holds a field of a higher order to its decoder, on what the
    // file says now.
    let first = played_share(project.path());
    assert_near(first, expected_share(AmbisonicOrder::new(1).unwrap()), "order 1");
    editor.type_into(ORDER, "3");
    editor.click(ORDER_SET);
    settle_in(&mut editor, ROWS, "Ambisonic order 3");
    let third = played_share(project.path());
    assert_near(third, expected_share(field()), "order 3");
    assert!(
        (first - third).abs() > 0.01,
        "the orders must sound different to prove anything: {first} {third}"
    );
    editor.stop();
}
