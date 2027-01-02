//! The sprite tasks: play a clip on a `SpriteAnimator` and observe its frame
//! or its finish.

use acacia_animation2d::{SpriteAnimationClip, SpriteAnimator, SpritePlayOptions, SpriteReplacement, engine};
use acacia_behavior::engine::BehaviorTaskField;
use acacia_behavior::engine::{NativeTask, NativeTaskContext, NativeTaskType};
use acacia_behavior::{ExitCause, LayerStatus};
use acacia_core::AssetId;
use acacia_core::playback::PlaybackStop;
use acacia_loader::AssetServer;

use crate::playback::{
    COMPLETION, Completion, Domain, OBSERVATION, Observation, PlaybackRun, TaskFailure, TaskPlayback, fail,
    playback_field, read_animator, target_field,
};

pub(crate) const OBSERVE_FINISHED: &str = "acacia.animation2d.observe-finished";
pub(crate) const OBSERVE_FRAME: &str = "acacia.animation2d.observe-frame";
pub(crate) const PLAY_SPRITE_CLIP: &str = "acacia.animation2d.play-sprite-clip";

const NO_ANIMATOR: &str = "The target has no SpriteAnimator.";

#[derive(Clone, Copy, Debug)]
struct FinishedConfig {
    target: u32,
    mode: Observation,
}

/// Observes that the animator finished its clip on the evaluation it reads.
struct ObserveFinished(FinishedConfig);

impl NativeTask for ObserveFinished {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let FinishedConfig { target, mode } = self.0;
        read_animator(
            context,
            OBSERVE_FINISHED,
            target,
            NO_ANIMATOR,
            SpriteAnimator::just_finished,
        )
        .map_or(LayerStatus::Failure, |(_, finished)| mode.answer(finished))
    }
}

#[derive(Clone, Copy, Debug)]
struct FrameConfig {
    frame: i32,
    target: u32,
    mode: Observation,
}

/// Observes that the animator shows a frame.
struct ObserveFrame(FrameConfig);

impl NativeTask for ObserveFrame {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let FrameConfig { frame, target, mode } = self.0;
        read_animator(
            context,
            OBSERVE_FRAME,
            target,
            NO_ANIMATOR,
            engine::animator_current_frame,
        )
        .map_or(LayerStatus::Failure, |(_, current)| {
            mode.answer(usize::try_from(frame).is_ok_and(|frame| current == Some(frame)))
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct PlayConfig {
    clip: AssetId,
    target: u32,
    playback: u32,
    speed: f32,
    replacement: SpriteReplacement,
    completion: Completion,
}

/// Plays a clip on the animator, owned by the task.
struct PlaySpriteClip {
    config: PlayConfig,
    run: Option<PlaybackRun>,
}

impl PlaySpriteClip {
    fn start(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let config = self.config;
        let Some((entity, handle)) = read_animator(
            context,
            PLAY_SPRITE_CLIP,
            config.target,
            NO_ANIMATOR,
            engine::animator_issue_playback,
        ) else {
            return LayerStatus::Failure;
        };
        let mut run = PlaybackRun::new(PLAY_SPRITE_CLIP, config.playback, config.completion);
        let Some(owner) = run.claim(context) else {
            return LayerStatus::Failure;
        };
        let speed = match engine::check_speed(config.speed) {
            Ok(speed) => speed,
            Err(err) => return fail(PLAY_SPRITE_CLIP, TaskFailure::InvalidConfiguration, &err.to_string()),
        };
        let world = context.world();
        let clip = engine::clip_handle(world.resource::<AssetServer>().as_deref(), config.clip);
        let options = SpritePlayOptions::default()
            .with_speed(speed)
            .with_owner(owner)
            .with_replacement(config.replacement);
        world.write::<SpriteAnimator>(entity, move |animator| {
            engine::animator_play_owned_as(animator, handle, clip, options);
        });
        let status = run.begin(
            context,
            TaskPlayback {
                domain: Domain::Sprite,
                entity,
                handle,
                owner,
            },
        );
        self.run = Some(run);
        status
    }
}

impl NativeTask for PlaySpriteClip {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        match &mut self.run {
            Some(run) => run.tick(context),
            None => self.start(context),
        }
    }

    fn exit(&mut self, context: &mut NativeTaskContext<'_, '_>, _cause: ExitCause) {
        if let Some(run) = &mut self.run {
            run.exit(context, PlaybackStop::Immediate);
        }
    }
}

fn mode_field() -> BehaviorTaskField {
    BehaviorTaskField::choice("Mode", false, &OBSERVATION, Some("Check"))
}

pub(crate) fn task_types() -> [NativeTaskType; 3] {
    [
        NativeTaskType::of_configured(
            OBSERVE_FINISHED,
            &[target_field(), mode_field()],
            |reader| FinishedConfig {
                target: reader.identifier("Target"),
                mode: Observation::read(reader),
            },
            |config| ObserveFinished(*config),
        ),
        NativeTaskType::of_configured(
            OBSERVE_FRAME,
            &[BehaviorTaskField::int("Frame", true, 0), target_field(), mode_field()],
            |reader| FrameConfig {
                frame: reader.int("Frame"),
                target: reader.identifier("Target"),
                mode: Observation::read(reader),
            },
            |config| ObserveFrame(*config),
        ),
        NativeTaskType::of_configured(
            PLAY_SPRITE_CLIP,
            &[
                BehaviorTaskField::asset_ref::<SpriteAnimationClip>("Clip", true),
                target_field(),
                playback_field(false),
                BehaviorTaskField::float("Speed", false, 1.0),
                BehaviorTaskField::choice("Replacement", false, &["Interrupt", "Reject"], Some("Interrupt")),
                BehaviorTaskField::choice("Completion", false, &COMPLETION, Some("WhenFinished")),
            ],
            |reader| PlayConfig {
                clip: reader.asset_ref::<SpriteAnimationClip>("Clip").id(),
                target: reader.identifier("Target"),
                playback: reader.identifier("Playback"),
                speed: reader.float("Speed"),
                replacement: match reader.enum_name("Replacement").as_str() {
                    "Reject" => SpriteReplacement::Reject,
                    _ => SpriteReplacement::Interrupt,
                },
                completion: Completion::read(reader),
            },
            |config| PlaySpriteClip {
                config: *config,
                run: None,
            },
        )
        .map(|declared| declared.with_write::<SpriteAnimator>()),
    ]
    .map(|declared| declared.expect("the sprite task types declare valid fields"))
}
