use super::*;
use acacia_audio_core::AudioMemory;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::command::ReflectCommand;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::state::render::reflections::ReflectionStorageInternal;
use acacia_audio_mixer::state::options::AudioPlacement;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer::{
    mixer::state::render::reflections::ReflectionLimits, mixer::state::render::reflections::ReflectionStorage,
};
use acacia_audio_spatial::spatial::paths::{VoicePath, VoiceTap};
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::spatial::rooms::RoomGraph2D;
use acacia_audio_spatial::spatial::rooms::RoomGraph3D;
use acacia_audio_spatial::spatial::rooms::reflections::ReflectiveRoom3D;
use acacia_audio_spatial::{
    schema::AudioReflectSettings, schema::AudioRoom, spatial::attenuation::AudioAttenuation,
    spatial::attenuation::AudioAttenuationMode, spatial::listeners::AudioListener,
};
use acacia_benchmark_support::reflection_fixture::mirrored;
use acacia_core::engine::ToScript;
use acacia_zone::{ZoneGeometry3D, ZoneShape3D};
use glam::{Quat, Vec3};

#[path = "reflect_checkpoint.rs"]
mod checkpoints;
#[path = "reflect_emitters.rs"]
mod emitters;
#[path = "reflect_taps.rs"]
mod taps;

const HALF: Vec3 = Vec3::new(5.0, 3.0, 4.0);
const SOURCE: Vec3 = Vec3::new(1.3, 0.7, -0.4);
const LISTENER: Vec3 = Vec3::new(-1.1, -0.5, 0.9);
const SPEED: f32 = 343.0;
const RATE: f32 = 48_000.0;

struct Scene {
    run: Run,
    graph: RoomGraph3D,
    rooms: Vec<ReflectiveRoom3D>,
}

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        sample_rate: 48_000,
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        speed_of_sound: SPEED,
        ..Default::default()
    }
}

impl Scene {
    fn with_config(config: AudioMixerSettings, settings: AudioReflectSettings, absorption: f32) -> Self {
        let geometry = ZoneGeometry3D::prepare(
            &ZoneShape3D::cuboid((HALF * 2.0).to_script()),
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::ONE,
        )
        .unwrap();
        let room = AudioRoom::default()
            .with_name("Hall")
            .unwrap()
            .with_room_tone(None)
            .unwrap()
            .with_room_tone_volume(1.0)
            .unwrap();
        let mut run = Run::configured(config);
        run.audio.set_reflection_settings(settings).unwrap();
        run.audio
            .set_listener(
                0,
                Some(AudioListener {
                    position: LISTENER.to_script(),
                    ..Default::default()
                }),
            )
            .unwrap();
        Self {
            run,
            graph: RoomGraph3D::new(&[(&room, 0, &geometry)], &[]),
            rooms: vec![ReflectiveRoom3D { geometry, absorption }],
        }
    }

    fn new(settings: AudioReflectSettings, absorption: f32) -> Self {
        Self::with_config(config(), settings, absorption)
    }

    fn update_paths(&mut self) {
        self.run.audio.update_room_paths(
            #[cfg(feature = "dimension-2d")]
            &RoomGraph2D::default(),
            &self.graph,
        );
    }

    fn update(&mut self) {
        let mut issues = Vec::new();
        self.run.audio.update_room_reflections(
            #[cfg(feature = "dimension-2d")]
            &RoomGraph2D::default(),
            #[cfg(feature = "dimension-2d")]
            &[],
            &self.graph,
            &self.rooms,
            &mut issues,
        );
        assert!(issues.is_empty(), "{issues:?}");
    }

    fn play(&mut self, clip: &AudioClip, position: Vec3, looping: bool) -> AudioVoiceId {
        self.run
            .audio
            .play(
                clip,
                &AudioPlayOptions {
                    looping,
                    placement: Some(AudioPlacement::At3D(position.to_script())),
                    attenuation: Some(ATTENUATION),
                    ..Default::default()
                },
            )
            .unwrap()
    }
}

const ATTENUATION: AudioAttenuation = AudioAttenuation {
    min_distance: 1.0,
    max_distance: 1_000.0,
    model: AudioAttenuationMode::Inverse,
};

fn settings(max_order: u8) -> AudioReflectSettings {
    AudioReflectSettings {
        enabled: true,
        max_order,
        max_reflections: 1_024,
        max_distance: 1_000.0,
        level_db: 0.0,
    }
}

fn impulse() -> AudioClip {
    let mut samples = vec![0.0; 8];
    samples[0] = 1.0;
    AudioClip::buffered(samples.into(), 48_000, 1, 8, 8.0 / 48_000.0)
}

/// A steady signal, so a settled block holds its gain.
fn steady() -> AudioClip {
    AudioClip::buffered(vec![0.5; 4_800].into(), 48_000, 1, 4_800, 0.1)
}

struct Arrival {
    frame: usize,
    gain: f32,
    pan: (f32, f32),
}

/// What one mirrored source sends a listener with the default pose, worked out
/// from the geometry: when it arrives after the direct sound, how loud, and how
/// the constant-power law splits it.
fn arrival_at(listener: Vec3, image: Vec3, bounces: u32, absorption: f32) -> Arrival {
    let length = image.distance(listener);
    let later = length - SOURCE.distance(listener);
    let direction = (image - listener).normalize();
    // The default listener faces +Z with +Y up.
    let right = Vec3::Z.cross(Vec3::Y);
    let azimuth = direction.dot(right).atan2(direction.dot(Vec3::Z));
    let angle = azimuth.sin().asin();
    let theta = (angle + std::f32::consts::FRAC_PI_2) * 0.5;
    Arrival {
        frame: (later / SPEED * RATE).round() as usize,
        gain: (1.0 - absorption).powf(bounces as f32 * 0.5) / length.max(1.0),
        pan: (theta.cos(), theta.sin()),
    }
}

fn arrival(image: Vec3, bounces: u32, absorption: f32) -> Arrival {
    arrival_at(LISTENER, image, bounces, absorption)
}

fn arrivals(order: u8, absorption: f32) -> Vec<Arrival> {
    let mut arrivals: Vec<_> = mirrored(Vec3::ZERO, HALF, Quat::IDENTITY, SOURCE, order)
        .into_iter()
        .map(|(image, bounces)| arrival(image, bounces, absorption))
        .collect();
    arrivals.sort_by_key(|arrival| arrival.frame);
    arrivals
}

fn at(samples: &[f32], frame: usize) -> (f32, f32) {
    (samples[frame * 2], samples[frame * 2 + 1])
}

fn magnitude((left, right): (f32, f32)) -> f32 {
    left.hypot(right)
}

fn impulse_response(settings: AudioReflectSettings, absorption: f32, frames: usize) -> Vec<f32> {
    let mut scene = Scene::new(settings, absorption);
    scene.play(&impulse(), SOURCE, false);
    scene.update();
    scene.run.render(frames);
    std::mem::take(&mut scene.run.samples)
}

fn direct_unit(samples: &[f32]) -> f32 {
    magnitude(at(samples, 0)) * SOURCE.distance(LISTENER)
}

#[test]
fn an_impulse_arrives_when_and_as_loud_as_its_mirrored_source_predicts() {
    for (order, count) in [(1, 6), (2, 24)] {
        let expected = arrivals(order, 0.0);
        assert_eq!(expected.len(), count);
        let frames = expected.last().unwrap().frame + 64;
        let samples = impulse_response(settings(order), 0.0, frames);
        let unit = direct_unit(&samples);
        assert!(unit > 0.1, "{unit}");
        for arrival in &expected {
            assert!(arrival.frame > 0);
            let sample = at(&samples, arrival.frame);
            let wanted = arrival.gain * unit;
            assert!(
                (magnitude(sample) - wanted).abs() < wanted * 1e-3,
                "frame {}: {} != {wanted}",
                arrival.frame,
                magnitude(sample)
            );
            let (left, right) = (sample.0 / magnitude(sample), sample.1 / magnitude(sample));
            assert!((left - arrival.pan.0).abs() < 1e-3, "{left} {:?}", arrival.pan);
            assert!((right - arrival.pan.1).abs() < 1e-3, "{right} {:?}", arrival.pan);
        }
        // Nothing else sounds: every frame is the direct sound or an image.
        for frame in 1..frames {
            if !expected.iter().any(|arrival| arrival.frame == frame) {
                assert_eq!(at(&samples, frame), (0.0, 0.0), "frame {frame}");
            }
        }
    }
}

#[test]
fn the_images_this_scene_tests_arrive_one_at_a_time() {
    let expected = arrivals(2, 0.0);
    assert!(expected.windows(2).all(|pair| pair[0].frame < pair[1].frame));
}

#[test]
fn distance_and_count_silence_the_paths_they_cut() {
    let everything = arrivals(2, 0.0);
    let frames = everything.last().unwrap().frame + 64;
    let lengths = |image: &(Vec3, u32)| image.0.distance(LISTENER);
    let mut images = mirrored(Vec3::ZERO, HALF, Quat::IDENTITY, SOURCE, 2);
    images.sort_by(|a, b| lengths(a).total_cmp(&lengths(b)));

    let cut = (lengths(&images[9]) + lengths(&images[10])) * 0.5;
    let samples = impulse_response(
        AudioReflectSettings {
            max_distance: cut,
            ..settings(2)
        },
        0.0,
        frames,
    );
    let heard = |samples: &[f32]| {
        everything
            .iter()
            .filter(|arrival| magnitude(at(samples, arrival.frame)) > 0.0)
            .count()
    };
    assert_eq!(heard(&samples), 10);
    for (image, bounces) in &images[..10] {
        let arrival = arrival(*image, *bounces, 0.0);
        assert!(magnitude(at(&samples, arrival.frame)) > 0.0);
    }

    let samples = impulse_response(
        AudioReflectSettings {
            max_reflections: 3,
            ..settings(2)
        },
        0.0,
        frames,
    );
    assert_eq!(heard(&samples), 3);
    for (image, bounces) in &images[..3] {
        let arrival = arrival(*image, *bounces, 0.0);
        assert!(magnitude(at(&samples, arrival.frame)) > 0.0);
    }
}

#[test]
fn absorption_lowers_a_reflection_by_what_the_bounces_take() {
    let absorption = 0.36;
    let frames = arrivals(2, 0.0).last().unwrap().frame + 64;
    let open = impulse_response(settings(2), 0.0, frames);
    let dull = impulse_response(settings(2), absorption, frames);
    assert_eq!(at(&open, 0), at(&dull, 0), "the direct sound hits no wall");
    for (image, bounces) in mirrored(Vec3::ZERO, HALF, Quat::IDENTITY, SOURCE, 2) {
        let arrival = arrival(image, bounces, 0.0);
        // 0.64 of the energy survives a bounce, so 0.8 of the amplitude.
        let wanted = 0.8f32.powi(bounces as i32);
        let ratio = magnitude(at(&dull, arrival.frame)) / magnitude(at(&open, arrival.frame));
        assert!((ratio - wanted).abs() < 1e-3, "{ratio} != {wanted}");
    }
}

#[test]
fn level_scales_the_reflections_and_leaves_the_direct_sound() {
    let frames = arrivals(1, 0.0).last().unwrap().frame + 64;
    let open = impulse_response(settings(1), 0.0, frames);
    let down = impulse_response(
        AudioReflectSettings {
            level_db: -6.0,
            ..settings(1)
        },
        0.0,
        frames,
    );
    assert_eq!(at(&open, 0), at(&down, 0));
    let wanted = 10f32.powf(-6.0 / 20.0);
    for arrival in arrivals(1, 0.0) {
        let ratio = magnitude(at(&down, arrival.frame)) / magnitude(at(&open, arrival.frame));
        assert!((ratio - wanted).abs() < 1e-3, "{ratio} != {wanted}");
    }
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

/// A looping voice the listener hears with nothing but `prepare` done to it.
fn plain_render(prepare: impl FnOnce(&mut Scene, AudioVoiceId)) -> Vec<f32> {
    let mut scene = Scene::new(AudioReflectSettings::default(), 0.0);
    let voice = scene.play(&clip(), SOURCE, true);
    prepare(&mut scene, voice);
    scene.run.render(131);
    scene.run.render(977);
    std::mem::take(&mut scene.run.samples)
}

#[test]
fn reflections_off_leave_the_mix_byte_identical() {
    let reference = bits(&plain_render(|_, _| {}));
    assert!(reference.iter().any(|sample| *sample != 0));

    let with_a_room = plain_render(|scene, voice| {
        let before = scene.run.rx.len();
        scene.update();
        assert_eq!(scene.run.rx.len(), before, "no command for reflections");
        assert!(scene.run.audio.voice_reflections(voice).is_empty());
    });
    assert_eq!(bits(&with_a_room), reference);

    let no_rooms = plain_render(|scene, _| {
        let before = scene.run.rx.len();
        let mut issues = Vec::new();
        let graph = RoomGraph3D::new(&[], &[]);
        scene.run.audio.update_room_reflections(
            #[cfg(feature = "dimension-2d")]
            &RoomGraph2D::default(),
            #[cfg(feature = "dimension-2d")]
            &[],
            &graph,
            &[],
            &mut issues,
        );
        assert_eq!(scene.run.rx.len(), before);
    });
    assert_eq!(bits(&no_rooms), reference);

    let enabled_with_no_rooms = plain_render(|scene, voice| {
        let before = scene.run.rx.len();
        scene.run.audio.set_reflection_settings(settings(2)).unwrap();
        let mut issues = Vec::new();
        let graph = RoomGraph3D::new(&[], &[]);
        scene.run.audio.update_room_reflections(
            #[cfg(feature = "dimension-2d")]
            &RoomGraph2D::default(),
            #[cfg(feature = "dimension-2d")]
            &[],
            &graph,
            &[],
            &mut issues,
        );
        assert_eq!(scene.run.rx.len(), before, "no room needs no storage");
        assert!(scene.run.audio.voice_reflections(voice).is_empty());
    });
    assert_eq!(bits(&enabled_with_no_rooms), reference);

    let storage_with_no_taps = plain_render(|scene, _| {
        prepare(&scene.run, storage(limits()));
    });
    assert_eq!(bits(&storage_with_no_taps), reference);
}

fn storage(limits: ReflectionLimits) -> ReflectionStorage {
    ReflectionStorage::new(limits, &AudioMemory::default()).unwrap()
}

fn limits() -> ReflectionLimits {
    ReflectionLimits {
        slots: 4,
        entries: 8,
        delay_frames: 2_048,
        taps: 8,
        max_frames: 64,
    }
}

fn prepare(run: &Run, storage: ReflectionStorage) {
    run.audio
        .try_send(AudioCommand::Reflect(ReflectCommand::Prepare {
            storage: Box::new(storage),
        }))
        .unwrap();
}

fn set_taps(run: &Run, voice_id: AudioVoiceId, taps: &[VoiceTap]) {
    run.audio
        .try_send(AudioCommand::Reflect(ReflectCommand::SetVoiceTaps {
            voice_id,
            taps: taps.into(),
        }))
        .unwrap();
}

fn tap(delay_frames: u32) -> VoiceTap {
    VoiceTap {
        id: delay_frames,
        listener: 0,
        path: VoicePath {
            gain: 0.5,
            ..Default::default()
        },
        delay_frames,
    }
}

#[test]
fn turning_reflections_off_fades_them_and_leaves_the_voice_alone() {
    let reference = {
        let mut scene = Scene::new(AudioReflectSettings::default(), 0.0);
        scene.play(&clip(), SOURCE, true);
        scene.run.render(4_096);
        std::mem::take(&mut scene.run.samples)
    };
    let mut scene = Scene::new(settings(1), 0.0);
    let voice = scene.play(&clip(), SOURCE, true);
    scene.update();
    assert_eq!(scene.run.audio.voice_reflections(voice).len(), 6);
    scene.run.render(1_024);

    let mut off = settings(1);
    off.enabled = false;
    scene.run.audio.set_reflection_settings(off).unwrap();
    scene.update();
    assert!(scene.run.audio.voice_reflections(voice).is_empty());
    let queued = scene.run.rx.len();
    scene.update();
    assert_eq!(scene.run.rx.len(), queued, "nothing is left to take back");
    scene.run.render(3_072);

    // 256 frames of fade rendered in whole blocks, then only the direct sound.
    let settled = (1_024 + 256 + 64) * 2;
    assert_ne!(bits(&scene.run.samples[..1_024 * 2]), bits(&reference[..1_024 * 2]));
    assert_eq!(bits(&scene.run.samples[settled..]), bits(&reference[settled..]));
}

#[test]
fn replay_renders_the_reflections_at_any_block_size() {
    let mut scene = Scene::new(settings(2), 0.0);
    let capture = scene.run.audio.capture_commands(Default::default()).unwrap();
    let voice = scene.play(&clip(), SOURCE, true);
    scene.update();
    assert_eq!(scene.run.audio.voice_reflections(voice).len(), 24);
    scene.run.render(131);
    // The voice moves and every tap glides somewhere else while it plays.
    scene
        .run
        .audio
        .try_send(AudioCommand::SetVoicePosition {
            voice_id: voice,
            position: Vec3::new(-2.0, 1.0, 1.5),
            source_rotation: None,
        })
        .unwrap();
    scene.update();
    scene.run.render(1_009);
    // Reflections leave too, so fades and retired taps replay as well.
    let mut off = settings(2);
    off.enabled = false;
    scene.run.audio.set_reflection_settings(off).unwrap();
    scene.update();
    scene.run.render(2_048);
    let log = checkpoint::finish(scene.run, capture);
    let names: Vec<_> = log
        .commands
        .iter()
        .map(|command| format!("{:?}", command.command))
        .filter(|command| command.contains("Unavailable"))
        .collect();
    assert_eq!(names, Vec::<String>::new(), "every command must replay");
}

#[test]
fn replay_rebuilds_prepared_storage_from_the_log() {
    let mut scene = Scene::new(AudioReflectSettings::default(), 0.0);
    let capture = scene.run.audio.capture_commands(Default::default()).unwrap();
    let voice = scene.play(&clip(), SOURCE, true);
    prepare(&scene.run, storage(limits()));
    set_taps(&scene.run, voice, &[tap(300), tap(17)]);
    scene.run.render(257);
    prepare(
        &scene.run,
        storage(ReflectionLimits {
            delay_frames: 8_192,
            ..limits()
        }),
    );
    set_taps(&scene.run, voice, &[tap(5_000)]);
    scene.run.render(6_000);
    set_taps(&scene.run, voice, &[]);
    scene.run.render(512);
    let log = checkpoint::finish(scene.run, capture);
    let json = serde_json::to_string(&log.commands).unwrap();
    assert!(json.contains("delay_frames"));
    assert!(!json.contains("unavailable"), "{json}");
}
