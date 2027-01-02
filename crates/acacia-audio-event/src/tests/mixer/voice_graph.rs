//! What a voice's way through the mix reads back: the windows over its buses and
//! its routes through the rooms. The mixer reads the meters the engine writes,
//! as it does in a running game.

use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioVoiceId, clip::AudioClip};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_device::{AudioMixer, AudioState};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_mixer::mixer::state::delivery::MixerDeliveryInternal;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::AudioPlacement;
use acacia_audio_mixer::{
    config::AudioMixerSettings, schema::hdr::AudioHdrConfig, schema::hdr::AudioHdrReleaseMode,
    state::options::AudioPlayOptions,
};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::{schema::AudioPortal, schema::AudioRoom, spatial::listeners::AudioListener};
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToScript;
use std::sync::Arc;

use crate::*;

const MASTER: AudioBusId = AudioBusId::MASTER;
const BLOCK: usize = 480;
/// Full-scale controls sit 12 dB over this window, so it holds 9 dB.
const WINDOW: AudioHdrConfig = AudioHdrConfig {
    threshold_db: -12.0,
    ratio: 4.0,
    attack_seconds: 0.0,
    release_seconds: 0.0,
    release_mode: AudioHdrReleaseMode::Exponential,
};

struct Mix {
    audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    receiver: acacia_audio_clock::transport::RuntimeReceiver<acacia_audio_mixer::state::RuntimeAudioCommand>,
    _reclaims: acacia_audio_mixer::mixer::reclaim::ReclaimSender,
}

impl Mix {
    fn new() -> Self {
        let config = AudioMixerSettings {
            buffer_size: 1024,
            ..Default::default()
        };
        let engine = MixerEngine::new_from_config(&config);
        let control = acacia_audio_io::runtime_control::AudioRuntimeControl::new(Default::default());
        control.set_render_resources(engine.render_resources().unwrap());
        let generation = control.begin_generation();
        let (sender, receiver) = acacia_audio_clock::transport::runtime_channel(64);
        let (_reclaims, reclaim_rx) = acacia_audio_mixer::mixer::reclaim::reclaim_channel(4, &control.memory).unwrap();
        let audio = AudioState::from_runtime(
            sender,
            engine.clock_handle(),
            acacia_audio_voice::stream::diagnostics::AudioDiagnostics::default(),
            reclaim_rx,
            control,
            generation,
            true,
            &config,
        )
        .unwrap();
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        Self {
            audio,
            mixer,
            engine,
            receiver,
            _reclaims,
        }
    }

    fn render(&mut self) {
        while let Ok(command) = self.receiver.pop() {
            self.engine.apply_command(command.command).unwrap();
        }
        self.engine.prepare_delivery_render(BLOCK).unwrap();
        let mut output = vec![0.0; BLOCK * 2];
        self.engine.render(&mut output, BLOCK, 2, 48_000);
        self.engine.advance_clock(BLOCK as u64);
    }

    fn hold(&mut self, options: AudioPlayOptions) -> AudioVoiceId {
        let clip = AudioClip::buffered(
            Arc::from([0.5; BLOCK]),
            48_000,
            1,
            BLOCK as u64,
            BLOCK as f64 / 48_000.0,
        );
        self.audio
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    ..options
                },
            )
            .unwrap()
    }

    fn section(&self) -> Option<MixInspection> {
        AudioInspection::capture(&self.audio, &self.mixer, None, None).mix
    }
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} against {expected}");
}

#[test]
fn the_reduction_reads_what_the_window_is_doing() {
    let mut mix = Mix::new();
    mix.audio.set_bus_hdr(MASTER, Some(WINDOW)).unwrap();
    mix.hold(Default::default());
    mix.render();
    mix.render();
    let read = mix.mixer.bus_hdr(MASTER).expect("the window is running");
    assert_eq!(read.bus, MASTER);
    close(read.threshold_db, -12.0);
    close(read.ratio, 4.0);
    close(read.reduction_db, 9.0);
    close(read.reduction_db, mix.engine.graph.hdr.reduction_db(0));
    assert_eq!(mix.section().unwrap().hdr, vec![read]);
}

#[test]
fn a_window_with_nothing_under_it_is_listed_and_lowers_nothing() {
    let mut mix = Mix::new();
    assert_eq!(mix.mixer.bus_hdr(MASTER), None, "no window yet");
    assert!(mix.section().is_none());
    mix.audio.set_bus_hdr(MASTER, Some(WINDOW)).unwrap();
    mix.render();
    let section = mix.section().expect("a window is enough for a section");
    assert_eq!(section.hdr.len(), 1);
    close(section.hdr[0].reduction_db, 0.0);
}

#[test]
fn a_cleared_window_reads_nothing() {
    let mut mix = Mix::new();
    mix.audio.set_bus_hdr(MASTER, Some(WINDOW)).unwrap();
    let voice = mix.hold(Default::default());
    mix.render();
    mix.audio.set_bus_hdr(MASTER, None).unwrap();
    mix.render();
    assert_eq!(mix.mixer.bus_hdr(MASTER), None);
    assert!(mix.section().unwrap().hdr.is_empty());
    mix.audio.stop(voice, AudioFade::IMMEDIATE).unwrap();
}

#[test]
fn a_bus_the_game_does_not_have_reads_nothing() {
    let mix = Mix::new();
    assert_eq!(mix.mixer.bus_hdr(AudioBusId::from_raw(u32::MAX)), None);
}

#[test]
fn a_voice_with_no_route_and_a_mix_with_no_window_say_nothing_of_them() {
    let mut mix = Mix::new();
    mix.hold(Default::default());
    mix.render();
    let json = serde_json::to_value(mix.section().unwrap()).unwrap();
    assert_eq!(json.get("hdr"), None);
    assert_eq!(json["voices"][0].get("paths"), None);
    let read: MixInspection = serde_json::from_value(json).unwrap();
    assert!(read.hdr.is_empty());
    assert!(read.voices[0].paths.is_empty());
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_voice_heard_through_a_door_reads_its_route() {
    #[cfg(feature = "dimension-2d")]
    use acacia_audio_spatial::spatial::rooms::RoomGraph2D;
    use acacia_audio_spatial::spatial::rooms::RoomGraph3D;
    use acacia_zone::{ZoneGeometry3D, ZoneShape3D};
    use glam::{Quat, Vec3};

    let kitchen_at = Vec3::new(10.0, 0.0, 0.0);
    let ball = |center, radius| {
        ZoneGeometry3D::prepare(&ZoneShape3D::sphere(radius), center, Quat::IDENTITY, Vec3::ONE).unwrap()
    };
    let room = |name: &str, center| {
        (
            AudioRoom::default()
                .with_name(name)
                .unwrap()
                .with_room_tone(None)
                .unwrap()
                .with_room_tone_volume(1.0)
                .unwrap(),
            0,
            ball(center, 4.0),
        )
    };
    let (hall, kitchen) = (room("Hall", Vec3::ZERO), room("Kitchen", kitchen_at));
    let door = AudioPortal::default()
        .with_name("Door")
        .unwrap()
        .with_front_room(Some("Hall".into()))
        .unwrap()
        .with_back_room(Some("Kitchen".into()))
        .unwrap()
        .with_openness(0.5)
        .unwrap();
    let door_geom = ball(Vec3::new(5.0, 0.0, 0.0), 1.0);
    let graph = RoomGraph3D::new(
        &[(&hall.0, hall.1, &hall.2), (&kitchen.0, kitchen.1, &kitchen.2)],
        &[(&door, &door_geom)],
    );

    let mut mix = Mix::new();
    let voice = mix.hold(AudioPlayOptions {
        placement: Some(AudioPlacement::At3D(Vector3::ZERO)),
        ..Default::default()
    });
    mix.audio
        .set_listener(
            0,
            Some(AudioListener {
                position: kitchen_at.to_script(),
                ..Default::default()
            }),
        )
        .unwrap();
    mix.audio.update_room_paths(
        #[cfg(feature = "dimension-2d")]
        &RoomGraph2D::default(),
        &graph,
    );
    mix.render();
    let section = mix.section().unwrap();
    let reading = section.voices.iter().find(|read| read.voice == voice);
    let paths = &reading.expect("the voice is listed").paths;
    assert_eq!(
        paths,
        &[VoicePathInspection {
            listener: 0,
            path: mix.audio.voice_paths(voice).0[0].expect("a route"),
        }]
    );
    close(paths[0].path.gain, 0.5);
    let json = serde_json::to_value(&section).unwrap();
    let read: MixInspection = serde_json::from_value(json).unwrap();
    assert_eq!(&read.voices[0].paths, paths);
}
