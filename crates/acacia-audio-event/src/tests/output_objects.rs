use acacia_app::App;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;

use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_device::state::output::objects::NamedSpatializer;
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_mixer::{command::AudioCommand, schema::output::AudioObjectConfig};
use acacia_audio_spatial::spatial::spatializer::AudioSpatializer;
use acacia_loader::AssetLoaderPlugin;
use crossbeam_channel::Receiver;
use glam::Vec3;

use crate::{AudioInspection, AudioLiveContext, AudioLiveEdit, AudioPlugin, MixerEngine};
use acacia_audio_core::{AudioClip, AudioSpeakerLayout};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_mixer::{
    config::AudioMixerSettings, state::options::AudioPlacement, state::options::AudioPlayOptions,
};
use acacia_audio_spatial::spatial::hrtf::HrtfSpatializer;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

/// Rendered differently from panning, so a mix says which voice took which path.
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

struct Engine {
    audio: AudioState,
    mixer: MixerEngine,
    commands: Receiver<AudioCommand>,
    control: AudioMixer,
}

impl Engine {
    /// `default` renders every voice that names no spatializer.
    fn new(default: Option<&str>) -> Self {
        let config = AudioMixerSettings {
            buffer_size: 128,
            mix_layout: Some(AudioSpeakerLayout::stereo()),
            physical_voices: 8,
            virtual_voices: 16,
            ..Default::default()
        };
        let (sender, commands) = crossbeam_channel::bounded(64);
        let mut audio = AudioState::new(sender, &config);
        audio
            .register_spatializer("marked", |_| Ok(Box::new(Marked([0.2, 0.7]))))
            .unwrap();
        audio
            .register_spatializer("named", |_| Ok(Box::new(Marked([0.6, 0.1]))))
            .unwrap();
        audio
            .set_default_spatializer(default.map(acacia_audio_spatial::AudioSpatializer::new).as_ref())
            .unwrap();
        let mut mixer = MixerEngine::new_from_config(&config);
        mixer.clock = audio.clock_handle();
        let control = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        Self {
            audio,
            mixer,
            commands,
            control,
        }
    }

    fn objects(&mut self, max_objects: u32) {
        self.audio
            .set_audio_objects(
                &self.control,
                &AudioObjectConfig {
                    bus: "Master".into(),
                    max_objects,
                    fallback: AudioSpatializer::PANNING,
                },
            )
            .unwrap();
    }

    fn play(&mut self, voice: &TestVoice, spatializer: Option<&str>) -> AudioVoiceId {
        self.audio
            .play(
                &voice.clip,
                &AudioPlayOptions {
                    looping: true,
                    priority: acacia_audio_core::AudioPriority::new(voice.priority),
                    spatializer: spatializer.map(acacia_audio_spatial::AudioSpatializer::new),
                    placement: Some(AudioPlacement::At3D(voice.position.to_script())),
                    ..Default::default()
                },
            )
            .unwrap()
    }

    /// Commands and mixing in blocks of `block`, allocating and freeing nothing.
    fn render(&mut self, frames: usize, block: usize) -> Vec<f32> {
        let mut output = vec![0.0; frames * 2];
        for chunk in output.chunks_mut(block * 2) {
            let operations = measure_memory_operations(|| {
                for command in self.commands.try_iter() {
                    self.mixer.apply_command(command).unwrap();
                }
                let frames = chunk.len() / 2;
                self.mixer.render(chunk, frames, 2, 48_000);
                self.mixer.advance_clock(frames as u64);
            });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        }
        output
    }
}

struct TestVoice {
    clip: AudioClip,
    priority: u8,
    position: Vec3,
}

fn voice(tone: f32, priority: u8, position: Vec3) -> TestVoice {
    let frames = 4_800;
    let pcm: Vec<f32> = (0..frames)
        .map(|frame| (frame as f32 * tone * std::f32::consts::TAU / 48_000.0).sin() * 0.2)
        .collect();
    TestVoice {
        clip: AudioClip::buffered(pcm.into(), 48_000, 1, frames as u64, frames as f64 / 48_000.0),
        priority,
        position,
    }
}

/// Lowest priority first, so rank and start order disagree.
fn quartet() -> [TestVoice; 4] {
    [
        voice(300.0, 10, Vec3::new(-2.0, 0.0, 1.0)),
        voice(500.0, 200, Vec3::new(2.0, 0.0, 1.0)),
        voice(700.0, 100, Vec3::new(0.5, 1.0, -1.0)),
        voice(900.0, 100, Vec3::new(-0.5, -1.0, 2.0)),
    ]
}

/// Each voice alone, on the spatializer the test says it should have used.
fn solo(voice: &TestVoice, spatializer: Option<&str>, frames: usize) -> Vec<f32> {
    let mut engine = Engine::new(Some("marked"));
    engine.play(voice, spatializer);
    engine.render(frames, 64)
}

fn sum(parts: &[Vec<f32>]) -> Vec<f32> {
    let mut output = vec![0.0; parts[0].len()];
    for part in parts {
        for (sample, value) in output.iter_mut().zip(part) {
            *sample += value;
        }
    }
    output
}

fn assert_close(actual: &[f32], expected: &[f32], label: &str) {
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (actual - expected).abs() < 1e-4,
            "{label} sample {index}: {actual} != {expected}"
        );
    }
}

#[test]
fn over_budget_voices_fold_through_the_fallback_by_priority_and_then_age() {
    let voices = quartet();
    let expected = sum(&[
        solo(&voices[0], Some("panning"), 2_048),
        solo(&voices[1], None, 2_048),
        solo(&voices[2], None, 2_048),
        solo(&voices[3], Some("panning"), 2_048),
    ]);
    let everything_marked = sum(&[
        solo(&voices[0], None, 2_048),
        solo(&voices[1], None, 2_048),
        solo(&voices[2], None, 2_048),
        solo(&voices[3], None, 2_048),
    ]);
    let differs = expected
        .iter()
        .zip(&everything_marked)
        .any(|(a, b)| (a - b).abs() > 0.01);
    assert!(differs, "the fallback must be audible to prove anything");

    for block in [64, 37] {
        let mut engine = Engine::new(Some("marked"));
        let ids = voices.each_ref().map(|voice| engine.play(voice, None));
        engine.objects(2);
        engine.audio.service_audio_objects();
        assert_eq!(engine.audio.audio_objects(), [ids[1], ids[2]]);
        assert_eq!(
            engine.audio.folded_audio_objects().collect::<Vec<_>>(),
            [ids[0], ids[3]]
        );
        assert_close(&engine.render(2_048, block), &expected, "folded mix");
    }
}

#[test]
fn a_voice_stays_an_object_inside_the_budget() {
    let voices = quartet();
    let mut engine = Engine::new(Some("marked"));
    for voice in &voices {
        engine.play(voice, None);
    }
    engine.objects(4);
    let queued = engine.commands.len();
    engine.audio.service_audio_objects();
    assert_eq!(engine.audio.folded_audio_objects().count(), 0);
    assert_eq!(engine.commands.len(), queued, "nothing over budget, nothing to send");
    let expected = sum(&voices.each_ref().map(|voice| solo(voice, None, 1_024)));
    assert_close(&engine.render(1_024, 64), &expected, "unfolded mix");
}

/// The whole timeline, with a stop and a promotion in it, at two block sizes.
fn timeline(block: usize, voices: &[TestVoice; 4]) -> (Vec<f32>, [AudioVoiceId; 4], Vec<AudioVoiceId>) {
    let mut engine = Engine::new(Some("marked"));
    let ids = voices.each_ref().map(|voice| engine.play(voice, None));
    engine.objects(2);
    engine.audio.service_audio_objects();
    let mut output = engine.render(512, block);
    engine.audio.stop(ids[1], AudioFade::default()).unwrap();
    output.extend(engine.render(block.max(64), block));
    engine.audio.service_audio_objects();
    let folded = engine.audio.folded_audio_objects().collect();
    output.extend(engine.render(4_096, block));
    (output, ids, folded)
}

#[test]
fn stopping_an_object_promotes_the_next_voice_back_to_its_spatializer() {
    let voices = quartet();
    let (output, ids, folded) = timeline(64, &voices);
    assert_eq!(folded, [ids[0]]);
    // Well past the stop and the promotion's ramp the mix is the survivors,
    // with the promoted voice on the default spatializer again.
    let frames = output.len() / 2;
    let expected = sum(&[
        solo(&voices[0], Some("panning"), frames),
        solo(&voices[2], None, frames),
        solo(&voices[3], None, frames),
    ]);
    let tail = 1_024 * 2;
    assert_close(
        &output[output.len() - tail..],
        &expected[expected.len() - tail..],
        "after promotion",
    );
}

#[test]
fn the_fold_does_not_depend_on_the_block_size() {
    let voices = quartet();
    let frames = 512 + 64 + 4_096;
    let (reference, ..) = timeline(64, &voices);
    assert_eq!(reference.len(), frames * 2);
    let mut engine = Engine::new(Some("marked"));
    let ids = voices.each_ref().map(|voice| engine.play(voice, None));
    engine.objects(2);
    engine.audio.service_audio_objects();
    let mut output = engine.render(512, 37);
    engine.audio.stop(ids[1], AudioFade::default()).unwrap();
    output.extend(engine.render(64, 37));
    engine.audio.service_audio_objects();
    output.extend(engine.render(4_096, 37));
    assert_eq!(output, reference);
}

#[test]
fn only_positioned_voices_on_the_exact_bus_count() {
    let voices = quartet();
    let mut engine = Engine::new(Some("marked"));
    let object = engine.play(&voices[1], None);
    // No position, so never spatialized and never in the budget.
    engine
        .audio
        .play(
            &voices[0].clip,
            &AudioPlayOptions {
                looping: true,
                priority: acacia_audio_core::AudioPriority::new(255),
                ..Default::default()
            },
        )
        .unwrap();
    // Another bus entirely.
    let music = engine.control.find_bus("Music").unwrap();
    let elsewhere = engine
        .audio
        .play(
            &voices[2].clip,
            &AudioPlayOptions {
                looping: true,
                priority: acacia_audio_core::AudioPriority::new(255),
                bus: music,
                placement: Some(AudioPlacement::At3D(Vector3::UNIT_X)),
                ..Default::default()
            },
        )
        .unwrap();
    engine.objects(1);
    engine.audio.service_audio_objects();
    assert_eq!(engine.audio.audio_objects(), [object]);
    assert_eq!(engine.audio.folded_audio_objects().count(), 0);
    assert_ne!(object, elsewhere);
}

#[test]
fn clearing_returns_every_folded_voice() {
    let voices = quartet();
    let mut engine = Engine::new(Some("marked"));
    for voice in &voices {
        engine.play(voice, None);
    }
    engine.objects(1);
    engine.audio.service_audio_objects();
    assert_eq!(engine.audio.folded_audio_objects().count(), 3);
    engine.render(256, 64);
    engine.audio.clear_audio_objects();
    assert!(engine.audio.audio_object_config().is_none());
    engine.audio.service_audio_objects();
    assert_eq!(engine.audio.folded_audio_objects().count(), 0);
    let output = engine.render(2_048 + 256, 64);
    let expected = sum(&voices.each_ref().map(|voice| solo(voice, None, 256 + 2_048 + 256)));
    let tail = 1_024 * 2;
    assert_close(
        &output[output.len() - tail..],
        &expected[expected.len() - tail..],
        "after clearing",
    );
}

/// The default, the fallback, and the named spatializer each render differently,
/// so the mix says which one the voice is on at each step.
#[test]
fn a_voice_that_named_a_spatializer_returns_to_it_after_a_fold() {
    let voices = quartet();
    let frames = 4_096;
    let tail = 1_024 * 2;
    let mut engine = Engine::new(Some("marked"));
    let top = engine.play(&voices[1], None);
    let low = engine.play(&voices[0], Some("named"));
    engine.objects(1);
    engine.audio.service_audio_objects();
    assert_eq!(engine.audio.folded_audio_objects().collect::<Vec<_>>(), [low]);
    let output = engine.render(frames, 64);
    let folded = sum(&[
        solo(&voices[1], None, frames),
        solo(&voices[0], Some("panning"), frames),
    ]);
    assert_close(
        &output[output.len() - tail..],
        &folded[folded.len() - tail..],
        "folded through the fallback",
    );

    engine.audio.stop(top, AudioFade::default()).unwrap();
    engine.render(64, 64);
    engine.audio.service_audio_objects();
    assert_eq!(engine.audio.folded_audio_objects().count(), 0);
    let output = engine.render(frames, 64);
    let whole = frames + 64 + frames;
    let named = solo(&voices[0], Some("named"), whole);
    assert_close(
        &output[output.len() - tail..],
        &named[named.len() - tail..],
        "promoted back",
    );
}

/// An unregistered name must not hold up the voices ranked after it.
#[test]
fn a_voice_whose_spatializer_has_gone_returns_to_the_default() {
    let voices = quartet();
    let frames = 4_096;
    let mut engine = Engine::new(Some("marked"));
    let top = engine.play(&voices[1], None);
    let low = engine.play(&voices[0], Some("named"));
    engine.objects(1);
    engine.audio.service_audio_objects();
    engine.render(256, 64);
    let gone = NamedSpatializer::new("gone", &engine.audio.memory()).unwrap();
    let tracked = engine.audio.tracked_voices.get_mut(&low).unwrap();
    tracked.named_spatializer = Some(gone);

    engine.audio.stop(top, AudioFade::default()).unwrap();
    engine.render(64, 64);
    engine.audio.service_audio_objects();
    assert_eq!(engine.audio.audio_objects_error(), None);
    assert_eq!(engine.audio.audio_objects(), [low]);
    assert_eq!(engine.audio.folded_audio_objects().count(), 0);
    let output = engine.render(frames, 64);
    let default = solo(&voices[0], None, 256 + 64 + frames);
    let tail = 1_024 * 2;
    assert_close(
        &output[output.len() - tail..],
        &default[default.len() - tail..],
        "on the default",
    );
}

/// Ranking the same voices again sends nothing, so a stable mix costs no commands.
#[test]
fn a_settled_ranking_sends_nothing() {
    let voices = quartet();
    let mut engine = Engine::new(Some("marked"));
    for voice in &voices {
        engine.play(voice, None);
    }
    engine.objects(3);
    engine.audio.service_audio_objects();
    engine.render(64, 64);
    engine.objects(3);
    engine.audio.service_audio_objects();
    assert!(engine.commands.is_empty());
}

#[test]
fn a_bad_configuration_is_refused_and_changes_nothing() {
    let mut engine = Engine::new(None);
    let refused = |engine: &mut Engine, bus: &str, max_objects: u32, fallback: AudioSpatializer| {
        let config = AudioObjectConfig {
            bus: bus.into(),
            max_objects,
            fallback,
        };
        assert!(engine.audio.set_audio_objects(&engine.control, &config).is_err());
    };
    refused(&mut engine, "Nowhere", 4, AudioSpatializer::PANNING);
    refused(&mut engine, "Master", 0, AudioSpatializer::PANNING);
    #[cfg(not(feature = "hrtf"))]
    refused(&mut engine, "Master", 4, AudioSpatializer::HRTF);
    assert!(engine.audio.audio_object_config().is_none());
}

/// A fold landing on a voice that already finished retires its payload.
#[test]
fn a_fold_for_a_missing_voice_retires_its_payload_without_allocating() {
    let mut engine = Engine::new(None);
    let spatializer = engine.audio.prepare_fallback(&AudioSpatializer::PANNING).unwrap();
    engine
        .audio
        .send_voice_spatializer(AudioVoiceId::from_raw(u32::MAX), spatializer)
        .unwrap();
    engine.render(64, 64);
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

fn place(app: &mut App, tone: f32, priority: u8) -> AudioVoiceId {
    let clip = voice(tone, priority, Vec3::ZERO).clip;
    let bus = app.world.resource::<AudioMixer>().find_bus("Music").unwrap();
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                priority: acacia_audio_core::AudioPriority::new(priority),
                bus,
                placement: Some(AudioPlacement::At3D(Vector3::new(1.0, 0.0, 1.0))),
                ..Default::default()
            },
        )
        .unwrap()
}

/// The plugin ranks every frame, so a host only sets the configuration, and it
/// does so through the same live edit and inspection the editor uses.
#[test]
fn the_plugin_ranks_every_frame_and_edits_and_inspection_reach_it() {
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
    let mut app = app();
    let kept = place(&mut app, 300.0, 200);
    let folded = place(&mut app, 500.0, 10);
    assert!(inspect(&app).output.is_none());
    apply(
        &mut app,
        r#"{"operation":"set_objects","config":{"bus":"Music","max_objects":1,"fallback":"panning"}}"#,
    )
    .unwrap();
    app.run_once();
    let inspection = inspect(&app).output.unwrap().objects.unwrap();
    assert_eq!(inspection.bus, "Music");
    assert_eq!(inspection.max_objects, 1);
    assert_eq!(inspection.fallback, AudioSpatializer::PANNING);
    assert_eq!(inspection.objects, [kept]);
    assert_eq!(inspection.folded, [folded]);
    assert_eq!(inspection.error, None);

    assert!(
        apply(
            &mut app,
            r#"{"operation":"set_objects","config":{"bus":"Nowhere","max_objects":1,"fallback":"panning"}}"#,
        )
        .is_err()
    );
    assert_eq!(inspect(&app).output.unwrap().objects.unwrap().bus, "Music");

    apply(&mut app, r#"{"operation":"clear_objects"}"#).unwrap();
    app.run_once();
    assert!(inspect(&app).output.is_none());
}
