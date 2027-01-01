//! What a script plays through a source component, and the sources it spawns.

use acacia_audio_device::handles::AudioVoice;
use acacia_audio_mixer::components::{AudioSource2D, AudioSource3D, AudioSourceComponent as _};
use acacia_audio_mixer::state::options::{AudioPlacement, AudioPlayOptions};
use acacia_audio_voice::voice::source::AudioPlaybackState;
use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector2, Vector3};
use acacia_ecs::{Transform2D, Transform3D, WorldTransform3D};
use acacia_script_host::ctx::AssetHandle;
use acacia_script_host::engine::push_world_command;

use crate::{AudioSourceScriptExt, AudioSpawnOptions, AudioSpawnScriptExt};

use super::*;

struct Sources {
    rig: ScriptEventRig,
    clip: AssetRef<AudioClip>,
    source: Entity,
}

impl Sources {
    fn new() -> Self {
        let mut rig = ScriptEventRig::new();
        let clip = rig.register_clip("clips/tone", 4_800);
        let source = rig.harness.spawn();
        rig.harness.ctx(source, |ctx| {
            push_world_command(
                ctx,
                Box::new(move |world| {
                    let placed = Transform3D::identity().with_local_position(Vector3::new(1.0, 2.0, 3.0));
                    world.register_component::<AudioSource3D>("AudioSource3D");
                    world.register_component::<WorldTransform3D>("WorldTransform3D");
                    world.add_component(source, AudioSource3D::default());
                    world.add_component(source, placed.to_world());
                }),
            );
        });
        Self { rig, clip, source }
    }

    fn ctx<R>(&mut self, script: impl FnOnce(&mut ScriptCtx<'_>, &AssetHandle<AudioClip>, Entity) -> R) -> R {
        let (clip, source) = (self.clip, self.source);
        self.rig.harness.ctx(self.rig.node, |ctx| {
            let clip = Assets::load::<AudioClip>(ctx, clip).unwrap();
            script(ctx, &clip, source)
        })
    }

    fn assign(&mut self) {
        self.ctx(|ctx, clip, source| {
            ctx.get_on_mut::<AudioSource3D>(source)
                .unwrap()
                .set_sound(clip)
                .unwrap();
        });
    }

    fn started(&mut self) -> Vec<acacia_audio_mixer::command::VoiceStart> {
        self.rig
            .receiver
            .try_iter()
            .filter_map(|command| match command {
                AudioCommand::PlayVoice { start, .. } => Some(start),
                _ => None,
            })
            .collect()
    }
}

fn reason<T: std::fmt::Debug>(result: Result<T, AudioError>) -> &'static str {
    match result {
        Err(AudioError::InvalidParameter { reason, .. }) => reason,
        other => panic!("not refused: {other:?}"),
    }
}

fn playing(ctx: &ScriptCtx<'_>, voice: AudioVoice) -> AudioPlaybackState {
    voice.state(ctx).unwrap()
}

#[test]
fn a_source_plays_as_it_is_set_or_as_the_options_say() {
    let mut sources = Sources::new();
    sources.assign();
    sources.ctx(|ctx, _, source| {
        let component = ctx.get_on_mut::<AudioSource3D>(source).unwrap();
        assert!(component.has_sound());
        component.set_volume(0.25).unwrap();
        component.set_looping(true);

        AudioSource3D::play(ctx, source, None).unwrap();
        let options = AudioPlayOptions {
            volume: 0.5,
            ..Default::default()
        };
        AudioSource3D::play(ctx, source, Some(&options)).unwrap();
        assert!(ctx.get_on::<AudioSource3D>(source).unwrap().is_playing());
    });
    let started = sources.started();
    assert_eq!(started.len(), 2);
    assert_eq!((started[0].volume, started[0].looping), (0.25, true));
    assert_eq!((started[1].volume, started[1].looping), (0.5, false));
    for start in started {
        assert_eq!(start.spatial.unwrap().position, glam::Vec3::new(1.0, 2.0, 3.0));
    }
}

#[test]
fn stop_pause_and_resume_reach_every_voice_of_the_source() {
    let mut sources = Sources::new();
    sources.assign();
    sources.ctx(|ctx, _, source| {
        let voices = [(); 2].map(|()| AudioSource3D::play(ctx, source, None).unwrap());
        AudioSource3D::pause_all(ctx, source).unwrap();
        assert!(
            voices
                .iter()
                .all(|&voice| playing(ctx, voice) == AudioPlaybackState::Paused)
        );
        AudioSource3D::pause_all(ctx, source).unwrap();
        AudioSource3D::resume_all(ctx, source).unwrap();
        assert!(
            voices
                .iter()
                .all(|&voice| playing(ctx, voice) != AudioPlaybackState::Paused)
        );
        AudioSource3D::stop_all(ctx, source, AudioFade::IMMEDIATE).unwrap();
        assert!(!ctx.get_on::<AudioSource3D>(source).unwrap().is_playing());
        let state = ctx.resource::<Audio>().unwrap();
        assert_eq!(AudioState::of(&state).tracked_audio_sources.len(), 0);
    });
}

#[test]
fn a_source_that_cannot_play_says_why() {
    let mut sources = Sources::new();
    let bare = sources.rig.node;
    let dead = sources.rig.harness.spawn();
    sources.rig.harness.destroy(dead);
    sources.ctx(|ctx, _, source| {
        assert_eq!(reason(AudioSource3D::play(ctx, dead, None)), "the node is not alive");
        assert_eq!(
            reason(AudioSource3D::play(ctx, bare, None)),
            "the node has no such source component"
        );
        assert_eq!(reason(AudioSource3D::play(ctx, source, None)), "no sound is assigned");
        let placed = AudioPlayOptions {
            placement: Some(AudioPlacement::At3D(Vector3::ZERO)),
            ..Default::default()
        };
        assert_eq!(
            reason(AudioSource3D::play(ctx, source, Some(&placed))),
            "the source owns the placement; leave it out of the options"
        );
    });
    sources.assign();
    sources.ctx(|ctx, _, source| {
        push_world_command(
            ctx,
            Box::new(move |world| {
                world.set_component_enabled::<AudioSource3D>(source, false);
            }),
        );
    });
    sources.ctx(|ctx, _, source| {
        assert_eq!(
            reason(AudioSource3D::play(ctx, source, None)),
            "a disabled source cannot play"
        );
        let component = ctx.get_on_mut::<AudioSource3D>(source).unwrap();
        component.clear_sound();
        assert!(!component.has_sound());
        assert_eq!(component.settings().sound_id, None);
    });
    assert!(sources.started().is_empty());
}

#[test]
fn a_spawned_source_plays_on_a_node_of_its_own() {
    let mut sources = Sources::new();
    let position = glam::Vec3::new(4.0, 0.0, -1.0);
    let node = sources.ctx(|ctx, clip, _| {
        let options = AudioSpawnOptions {
            placement: Some(AudioPlacement::At3D(position.to_script())),
            ..Default::default()
        };
        Audio::spawn_3d(ctx, clip, &options).unwrap()
    });
    assert_eq!(sources.started()[0].spatial.as_ref().unwrap().position, position);
    sources.ctx(|ctx, clip, _| {
        let source = ctx.get_on::<AudioSource3D>(node).unwrap();
        assert!(source.is_playing());
        assert_eq!(source.settings().sound_id, Some(clip.asset_ref().id()));
        assert_eq!(
            ctx.get_on::<WorldTransform3D>(node).unwrap().position(),
            position.to_script()
        );
    });

    let quiet = sources.ctx(|ctx, clip, _| {
        let options = AudioSpawnOptions {
            placement: Some(AudioPlacement::At2D(Vector2::new(3.0, 5.0))),
            auto_play: false,
            ..Default::default()
        };
        assert!(Audio::spawn_3d(ctx, clip, &options).is_err());
        Audio::spawn_2d(ctx, clip, &options).unwrap()
    });
    assert!(sources.started().is_empty());
    sources.ctx(|ctx, _, _| {
        assert!(ctx.get_on::<AudioSource2D>(quiet).unwrap().has_sound());
        assert_eq!(
            ctx.get_on::<Transform2D>(quiet).unwrap().local_position(),
            Vector2::new(3.0, 5.0)
        );
    });
}

#[test]
fn a_source_spawned_on_a_node_keeps_the_settings_of_the_one_there() {
    let mut sources = Sources::new();
    let attached = |entity| AudioSpawnOptions {
        placement: Some(AudioPlacement::Attached3D(entity)),
        auto_destroy: true,
        ..Default::default()
    };
    let bare = sources.rig.node;
    sources.ctx(|ctx, clip, source| {
        ctx.get_on_mut::<AudioSource3D>(source).unwrap().set_pan(0.5).unwrap();
        assert_eq!(Audio::spawn_3d(ctx, clip, &attached(source)).unwrap(), source);
        let component = ctx.get_on::<AudioSource3D>(source).unwrap();
        assert!(component.has_sound() && component.is_playing());
        assert_eq!(component.pan(), 0.5);
    });
    sources.ctx(|ctx, clip, _| Audio::spawn_3d(ctx, clip, &attached(bare)).unwrap());
    sources.ctx(|ctx, _, source| {
        assert!(ctx.get_on::<AudioSource3D>(bare).unwrap().is_playing());
        assert!(ctx.is_alive(bare) && ctx.is_alive(source));
    });
    assert_eq!(sources.started().len(), 2);
}

#[test]
fn a_spawn_that_cannot_play_leaves_no_node() {
    let mut sources = Sources::new();
    let before = sources.ctx(|ctx, clip, _| {
        let options = AudioSpawnOptions {
            playback: AudioPlayOptions {
                volume: f32::NAN,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(matches!(
            Audio::spawn_3d(ctx, clip, &options),
            Err(AudioError::InvalidParameter { name: "volume", .. })
        ));
        let next = acacia_script_host::ctx::World::create_node(ctx, acacia_node::NodeDimension::D3, Default::default())
            .unwrap();
        ctx.destroy(next);
        next
    });
    sources.ctx(|ctx, _, _| assert!(!ctx.is_alive(before)));
    assert!(sources.started().is_empty());
}
