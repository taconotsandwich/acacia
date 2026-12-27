//! The 2D skeletal animation task: play an [`AnimationClip2D`] on a track of
//! an [`Animator2D`].

use acacia_animation_core::{AnimationFade, LoopMode};
use acacia_animation2d::tracks::{AnimationClip2D, TrackMixBlend, TrackPlayOptions2D};
use acacia_animation2d::{Animator2D, engine};
use acacia_behavior::engine::{NativeTask, NativeTaskContext, NativeTaskType};
use acacia_behavior::script::BehaviorTaskField;
use acacia_behavior::{ExitCause, LayerStatus};
use acacia_core::AssetId;
use acacia_core::playback::PlaybackStop;
use acacia_loader::AssetServer;

use crate::playback::{
    COMPLETION, Completion, Domain, PLAYBACK_STOP, PlaybackRun, TaskFailure, TaskPlayback, fail, playback_field,
    read_animator, read_stop, target_field,
};

pub(crate) const PLAY_TRACK_CLIP: &str = "acacia.animation2d.play-track-clip";

const NO_ANIMATOR: &str = "The target has no Animator2D.";

#[derive(Clone, Copy, Debug)]
struct PlayTrackConfig {
    clip: AssetId,
    track: i32,
    target: u32,
    playback: u32,
    loop_mode: LoopMode,
    mix_blend: TrackMixBlend,
    speed: f32,
    mix_duration: f32,
    completion: Completion,
    on_exit: PlaybackStop,
}

/// Plays a 2D skeletal clip on an [`Animator2D`] track, owned by the task.
struct PlayTrackClip {
    config: PlayTrackConfig,
    run: Option<PlaybackRun>,
}

impl PlayTrackClip {
    fn start(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let config = self.config;
        let Ok(track) = usize::try_from(config.track) else {
            return fail(
                PLAY_TRACK_CLIP,
                TaskFailure::InvalidConfiguration,
                "Track index must not be negative.",
            );
        };
        if let Err(err) = engine::check_animator_2d_track(track) {
            return fail(PLAY_TRACK_CLIP, TaskFailure::InvalidConfiguration, &err.to_string());
        }
        let speed = match engine::check_animator_2d_speed(config.speed) {
            Ok(speed) => speed,
            Err(message) => return fail(PLAY_TRACK_CLIP, TaskFailure::InvalidConfiguration, message),
        };
        let fade = match engine::check_animator_2d_fade(AnimationFade {
            seconds: config.mix_duration,
            ..AnimationFade::default()
        }) {
            Ok(fade) => fade,
            Err(err) => return fail(PLAY_TRACK_CLIP, TaskFailure::InvalidConfiguration, &err.to_string()),
        };

        let Some((entity, handle)) = read_animator(
            context,
            PLAY_TRACK_CLIP,
            config.target,
            NO_ANIMATOR,
            engine::animator_2d_issue_playback,
        ) else {
            return LayerStatus::Failure;
        };
        let mut run = PlaybackRun::new(PLAY_TRACK_CLIP, config.playback, config.completion);
        let Some(owner) = run.claim(context) else {
            return LayerStatus::Failure;
        };
        let world = context.world();
        let clip = engine::clip_2d_handle(world.resource::<AssetServer>().as_deref(), config.clip);
        let options = TrackPlayOptions2D::default()
            .with_loop_mode(config.loop_mode)
            .with_mix_blend(config.mix_blend)
            .with_time_scale(speed)
            .with_fade(fade)
            .with_owner(owner);
        world.write::<Animator2D>(entity, move |animator| {
            engine::animator_2d_play_track_owned_as(animator, handle, track, clip, options);
        });
        let status = run.begin(
            context,
            TaskPlayback {
                domain: Domain::Skeletal2D,
                entity,
                handle,
                owner,
            },
        );
        self.run = Some(run);
        status
    }
}

impl NativeTask for PlayTrackClip {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        match &mut self.run {
            Some(run) => run.tick(context),
            None => self.start(context),
        }
    }

    fn exit(&mut self, context: &mut NativeTaskContext<'_, '_>, _cause: ExitCause) {
        if let Some(run) = &mut self.run {
            run.exit(context, self.config.on_exit);
        }
    }
}

pub(crate) fn task_types() -> [NativeTaskType; 1] {
    [NativeTaskType::of_configured(
        PLAY_TRACK_CLIP,
        &[
            BehaviorTaskField::asset_ref::<AnimationClip2D>("Clip", true),
            BehaviorTaskField::int("Track", false, 0),
            target_field(),
            playback_field(false),
            BehaviorTaskField::choice("LoopMode", false, &["Once", "Loop", "PingPong"], Some("Once")),
            BehaviorTaskField::choice(
                "MixBlend",
                false,
                &["Setup", "First", "Replace", "Add"],
                Some("Replace"),
            ),
            BehaviorTaskField::float("Speed", false, 1.0),
            BehaviorTaskField::float("MixDuration", false, 0.0),
            BehaviorTaskField::choice("Completion", false, &COMPLETION, Some("WhenFinished")),
            BehaviorTaskField::choice("OnExit", false, &PLAYBACK_STOP, Some("BlendOut")),
        ],
        |reader| PlayTrackConfig {
            clip: reader.asset_ref::<AnimationClip2D>("Clip").id(),
            track: reader.int("Track"),
            target: reader.identifier("Target"),
            playback: reader.identifier("Playback"),
            loop_mode: match reader.enum_name("LoopMode").as_str() {
                "Loop" => LoopMode::Loop,
                "PingPong" => LoopMode::PingPong,
                _ => LoopMode::Once,
            },
            mix_blend: match reader.enum_name("MixBlend").as_str() {
                "Setup" => TrackMixBlend::Setup,
                "First" => TrackMixBlend::First,
                "Add" => TrackMixBlend::Add,
                _ => TrackMixBlend::Replace,
            },
            speed: reader.float("Speed"),
            mix_duration: reader.float("MixDuration"),
            completion: Completion::read(reader),
            on_exit: read_stop(reader, "OnExit"),
        },
        |config| PlayTrackClip {
            config: *config,
            run: None,
        },
    )
    .map(|declared| declared.with_write::<Animator2D>())
    .expect("the skeletal 2D task type declares valid fields")]
}
