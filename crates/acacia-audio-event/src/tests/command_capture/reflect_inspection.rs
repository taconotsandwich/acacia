use crate::AudioInspection;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::{AudioPlacement, AudioPlayOptions};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::spatial::rooms::RoomGraph2D;
use acacia_audio_spatial::spatial::rooms::RoomGraph3D;
use acacia_audio_spatial::spatial::rooms::reflections::ReflectiveRoom3D;
use acacia_audio_spatial::{
    schema::AudioReflectSettings, schema::AudioRoom, spatial::attenuation::AudioAttenuation,
    spatial::attenuation::AudioAttenuationMode, spatial::listeners::AudioListener,
};
use acacia_core::engine::ToScript;
use acacia_zone::{ZoneGeometry3D, ZoneShape3D};
use glam::{Quat, Vec3};

#[test]
fn inspection_and_live_edits_read_and_set_the_settings() {
    let mut scene = Scene::new(settings(1), 0.0);
    let voice = scene.play(&clip(), SOURCE, true);
    let mut mixer = AudioMixer::new(scene.run.audio.mixer_parts(), &config()).unwrap();
    let before = AudioInspection::capture(&scene.run.audio, &mixer, None, None);
    assert!(before.reflect.is_none());
    scene.update();
    let inspection = AudioInspection::capture(&scene.run.audio, &mixer, None, None);
    let reflect = inspection.reflect.unwrap();
    assert_eq!(reflect.settings, settings(1));
    assert_eq!(reflect.voices.len(), 1);
    assert_eq!(reflect.voices[0].voice, voice);
    assert_eq!(reflect.voices[0].taps.len(), 6);

    let edit: crate::live_update::AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "reflect",
        "edit": {
            "operation": "settings",
            "settings": { "enabled": true, "max_order": 3, "level_db": -3.0 },
        },
    }))
    .unwrap();
    let result = edit.apply(&mut crate::live_update::AudioLiveContext {
        audio: &mut scene.run.audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    });
    assert!(matches!(result, Ok(crate::live_update::AudioLiveEditResult::Accepted)));
    assert_eq!(scene.run.audio.reflection_settings().max_order, 3);

    let broken: crate::live_update::AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "reflect",
        "edit": {
            "operation": "settings",
            "settings": { "enabled": true, "max_order": 9 },
        },
    }))
    .unwrap();
    assert!(
        broken
            .apply(&mut crate::live_update::AudioLiveContext {
                audio: &mut scene.run.audio,
                mixer: &mut mixer,
                events: None,
                beat: None,
                input: None,
                processors: None,
                capture: None,
            })
            .is_err()
    );
    assert_eq!(scene.run.audio.reflection_settings().max_order, 3);
}

const HALF: Vec3 = Vec3::new(5.0, 3.0, 4.0);

const SOURCE: Vec3 = Vec3::new(1.3, 0.7, -0.4);

const LISTENER: Vec3 = Vec3::new(-1.1, -0.5, 0.9);

const SPEED: f32 = 343.0;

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

fn clip() -> AudioClip {
    let samples: Vec<_> = (0..256).map(|index| (index as f32 * 0.37).sin() * 0.4).collect();
    AudioClip::buffered(samples.into(), 24000, 1, 256, 256.0 / 24000.0)
}

struct Run {
    audio: AudioState,
    _rx: crossbeam_channel::Receiver<AudioCommand>,
}

impl Run {
    fn configured(config: AudioMixerSettings) -> Self {
        let (tx, rx) = crossbeam_channel::bounded(128);
        let audio = AudioState::new(tx, &config);
        Self { audio, _rx: rx }
    }
}
