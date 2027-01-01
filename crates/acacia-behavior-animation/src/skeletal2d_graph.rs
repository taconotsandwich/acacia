//! 2D animation graph and montage tasks on [`Animator2D`]: play a 2D montage or
//! graph state, queue a follow-on state after a keyed playback, and observe an
//! active montage slot or animation tag.

use std::sync::Arc;

use acacia_animation_core::{
    AnimationFade, AnimationRestart, AnimationSync, FollowOnOptions, SlotReplacement, StateTarget,
};
use acacia_animation2d::graph::AnimationGraph2D;
use acacia_animation2d::montage::Montage2D;
use acacia_animation2d::{Animator2D, engine};
use acacia_behavior::engine::{BehaviorTaskConfigReader, BehaviorTaskField};
use acacia_behavior::engine::{NativeTask, NativeTaskContext, NativeTaskType};
use acacia_behavior::{ExitCause, LayerStatus};
use acacia_core::playback::PlaybackStop;
use acacia_core::{AssetId, AssetState};
use acacia_curve::Ease;
use acacia_loader::{AssetServer, Handle};

use crate::playback::{
    COMPLETION, Completion, Domain, OBSERVATION, Observation, PLAYBACK_STOP, PlaybackRun, TaskFailure, TaskPlayback,
    fail, keyed, playback_field, read_animator, read_entity, read_stop, target_field,
};

pub(crate) const OBSERVE_MONTAGE_SLOT_2D: &str = "acacia.animation2d.observe-montage-slot";
pub(crate) const OBSERVE_TAG_2D: &str = "acacia.animation2d.observe-tag";
pub(crate) const PLAY_MONTAGE_2D: &str = "acacia.animation2d.play-montage";
pub(crate) const PLAY_STATE_2D: &str = "acacia.animation2d.play-state";
pub(crate) const QUEUE_STATE_2D: &str = "acacia.animation2d.queue-state";

pub(crate) const NO_ANIMATOR_2D: &str = "The target has no Animator2D.";

const SYNC: [&str; 2] = ["None", "NormalizedTime"];

fn read_sync(reader: &BehaviorTaskConfigReader<'_>) -> AnimationSync {
    match reader.enum_name("Sync").as_str() {
        "NormalizedTime" => AnimationSync::NormalizedTime,
        _ => AnimationSync::None,
    }
}

fn read_curve(reader: &BehaviorTaskConfigReader<'_>) -> Option<Ease> {
    Ease::from_name(&reader.string("Curve").unwrap_or_default())
}

fn state_target(task: &str, channel: u32, state: u32) -> Option<StateTarget> {
    match u16::try_from(state) {
        Ok(state) => Some(StateTarget { channel, state }),
        Err(_) => {
            fail(
                task,
                TaskFailure::InvalidConfiguration,
                "No channel has that many states.",
            );
            None
        }
    }
}

fn known_curve(task: &str, curve: Option<Ease>) -> Option<Ease> {
    if curve.is_none() {
        fail(task, TaskFailure::InvalidConfiguration, "Unknown Ease curve.");
    }
    curve
}

#[derive(Clone, Debug)]
struct SlotConfig2D {
    slot: Arc<str>,
    target: u32,
    mode: Observation,
}

struct ObserveMontageSlot2D(SlotConfig2D);

impl NativeTask for ObserveMontageSlot2D {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let SlotConfig2D { slot, target, mode } = &self.0;
        read_animator(
            context,
            OBSERVE_MONTAGE_SLOT_2D,
            *target,
            NO_ANIMATOR_2D,
            |animator: &Animator2D| engine::animator_2d_is_montage_active(animator, slot),
        )
        .map_or(LayerStatus::Failure, |(_, active)| mode.answer(active))
    }
}

#[derive(Clone, Debug)]
struct TagConfig2D {
    tag: Arc<str>,
    target: u32,
    mode: Observation,
}

struct ObserveTag2D(TagConfig2D);

impl NativeTask for ObserveTag2D {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let TagConfig2D { tag, target, mode } = &self.0;
        read_animator(
            context,
            OBSERVE_TAG_2D,
            *target,
            NO_ANIMATOR_2D,
            |animator: &Animator2D| engine::animator_2d_is_tag_active(animator, tag),
        )
        .map_or(LayerStatus::Failure, |(_, active)| mode.answer(active))
    }
}

#[derive(Clone, Copy, Debug)]
struct MontageConfig2D {
    montage: AssetId,
    target: u32,
    playback: u32,
    speed: f32,
    replacement: SlotReplacement,
    completion: Completion,
    on_exit: PlaybackStop,
}

struct PlayMontage2D {
    config: MontageConfig2D,
    asset: Option<Handle<Montage2D>>,
    run: Option<PlaybackRun>,
}

impl PlayMontage2D {
    fn start(&mut self, context: &mut NativeTaskContext<'_, '_>, montage: Arc<Montage2D>) -> LayerStatus {
        let config = self.config;
        let Some((entity, handle)) = read_animator(
            context,
            PLAY_MONTAGE_2D,
            config.target,
            NO_ANIMATOR_2D,
            engine::animator_2d_issue_playback,
        ) else {
            return LayerStatus::Failure;
        };
        let mut run = PlaybackRun::new(PLAY_MONTAGE_2D, config.playback, config.completion);
        let Some(owner) = run.claim(context) else {
            return LayerStatus::Failure;
        };
        let options = match engine::check_play_montage_2d(config.speed, owner, config.replacement, config.on_exit) {
            Ok(options) => options,
            Err(error) => return fail(PLAY_MONTAGE_2D, TaskFailure::InvalidConfiguration, &error.to_string()),
        };
        context.world().write::<Animator2D>(entity, move |animator| {
            engine::animator_2d_play_montage_as(animator, handle, &montage, config.montage, options);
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

    fn did_not_load(&self) -> LayerStatus {
        fail(
            PLAY_MONTAGE_2D,
            TaskFailure::MissingAsset,
            &format!("Montage2D '{}' did not load.", self.config.montage),
        )
    }
}

impl NativeTask for PlayMontage2D {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        if let Some(run) = &mut self.run {
            return run.tick(context);
        }
        if self.asset.is_none() {
            self.asset = context
                .world()
                .resource::<AssetServer>()
                .map(|server| server.load::<Montage2D>(self.config.montage));
        }
        let Some(asset) = &self.asset else {
            return self.did_not_load();
        };
        match asset.get() {
            Some(montage) => self.start(context, montage),
            None => match asset.state() {
                AssetState::Failed | AssetState::Missing => self.did_not_load(),
                _ => LayerStatus::Running,
            },
        }
    }

    fn exit(&mut self, context: &mut NativeTaskContext<'_, '_>, _cause: ExitCause) {
        if let Some(run) = &mut self.run {
            run.exit(context, self.config.on_exit);
        }
        self.asset = None;
    }
}

#[derive(Clone, Copy, Debug)]
struct StateConfig2D {
    channel: u32,
    state: u32,
    target: u32,
    playback: u32,
    fade: f32,
    curve: Option<Ease>,
    restart: AnimationRestart,
    sync: AnimationSync,
    completion: Completion,
    on_exit: PlaybackStop,
}

struct PlayState2D {
    config: StateConfig2D,
    run: Option<PlaybackRun>,
}

impl PlayState2D {
    fn start(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let config = self.config;
        let Some((entity, handle)) = read_animator(
            context,
            PLAY_STATE_2D,
            config.target,
            NO_ANIMATOR_2D,
            engine::animator_2d_issue_playback,
        ) else {
            return LayerStatus::Failure;
        };
        let mut run = PlaybackRun::new(PLAY_STATE_2D, config.playback, config.completion);
        let Some(owner) = run.claim(context) else {
            return LayerStatus::Failure;
        };
        let Some(target) = state_target(PLAY_STATE_2D, config.channel, config.state) else {
            return LayerStatus::Failure;
        };
        let Some(curve) = known_curve(PLAY_STATE_2D, config.curve) else {
            return LayerStatus::Failure;
        };
        let fade = AnimationFade {
            seconds: config.fade,
            curve,
        };
        let options = match acacia_animation_core::engine::check_play_state(fade, config.restart, config.sync, owner) {
            Ok(options) => options,
            Err(error) => return fail(PLAY_STATE_2D, TaskFailure::InvalidConfiguration, &error.to_string()),
        };
        context.world().write::<Animator2D>(entity, move |animator| {
            engine::animator_2d_play_state_as(animator, handle, target, options);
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

impl NativeTask for PlayState2D {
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

#[derive(Clone, Copy, Debug)]
struct QueueConfig2D {
    playback: u32,
    channel: u32,
    state: u32,
    fade: f32,
    curve: Option<Ease>,
    early_fade: f32,
    sync: AnimationSync,
    completion: Completion,
    on_exit: PlaybackStop,
}

struct QueueState2D {
    config: QueueConfig2D,
    run: Option<PlaybackRun>,
}

impl QueueState2D {
    fn start(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let config = self.config;
        let key = config.playback;
        if key == 0 {
            return fail(QUEUE_STATE_2D, TaskFailure::InvalidConfiguration, "No key to queue on.");
        }
        let (held, current) = {
            let keyed = keyed(context.state_mut(), key);
            (keyed.held_by_task, keyed.current)
        };
        if held {
            return fail(
                QUEUE_STATE_2D,
                TaskFailure::PlaybackHeldByTask,
                "A running task holds this key's playback.",
            );
        }
        let Some(predecessor) = current else {
            return fail(
                QUEUE_STATE_2D,
                TaskFailure::NoPlayback,
                &format!("Key {key} holds nothing to follow."),
            );
        };
        if predecessor.domain != Domain::Skeletal2D {
            return fail(
                QUEUE_STATE_2D,
                TaskFailure::IncompatiblePlayback,
                &format!("Key {key} does not hold a 2D skeletal state."),
            );
        }
        let Some(target) = state_target(QUEUE_STATE_2D, config.channel, config.state) else {
            return LayerStatus::Failure;
        };
        let Some(curve) = known_curve(QUEUE_STATE_2D, config.curve) else {
            return LayerStatus::Failure;
        };
        if let Err(error) = acacia_animation_core::engine::check_fade_seconds(config.fade)
            .and(acacia_animation_core::engine::check_fade_seconds(config.early_fade))
        {
            return fail(QUEUE_STATE_2D, TaskFailure::InvalidConfiguration, &error.to_string());
        }
        let Some(handle) = read_entity(
            context,
            QUEUE_STATE_2D,
            predecessor.entity,
            NO_ANIMATOR_2D,
            engine::animator_2d_issue_playback,
        ) else {
            return LayerStatus::Failure;
        };
        let options = FollowOnOptions {
            fade: config.fade,
            curve,
            early_fade: config.early_fade,
            sync: config.sync,
        };
        context
            .world()
            .write::<Animator2D>(predecessor.entity, move |animator| {
                engine::animator_2d_then_state_as(animator, handle, predecessor.handle, target, options);
            });
        let mut run = PlaybackRun::new(QUEUE_STATE_2D, key, config.completion);
        let status = run.begin(context, TaskPlayback { handle, ..predecessor });
        self.run = Some(run);
        status
    }
}

impl NativeTask for QueueState2D {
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

pub(crate) fn graph_2d_field() -> BehaviorTaskField {
    BehaviorTaskField::asset_ref::<AnimationGraph2D>("Graph", false)
}

fn mode_field() -> BehaviorTaskField {
    BehaviorTaskField::choice("Mode", false, &OBSERVATION, Some("Check"))
}

fn completion_field() -> BehaviorTaskField {
    BehaviorTaskField::choice("Completion", false, &COMPLETION, Some("WhenFinished"))
}

fn on_exit_field() -> BehaviorTaskField {
    BehaviorTaskField::choice("OnExit", false, &PLAYBACK_STOP, Some("BlendOut"))
}

fn text(reader: &BehaviorTaskConfigReader<'_>, field: &str) -> Arc<str> {
    reader.string(field).unwrap_or_default().into()
}

pub(crate) fn task_types() -> [NativeTaskType; 5] {
    [
        NativeTaskType::of_configured(
            OBSERVE_MONTAGE_SLOT_2D,
            &[
                BehaviorTaskField::string("Slot", true, None),
                target_field(),
                mode_field(),
                graph_2d_field(),
                BehaviorTaskField::asset_ref::<Montage2D>("Montage", false),
            ],
            |reader| SlotConfig2D {
                slot: text(reader, "Slot"),
                target: reader.identifier("Target"),
                mode: Observation::read(reader),
            },
            |config| ObserveMontageSlot2D(config.clone()),
        ),
        NativeTaskType::of_configured(
            OBSERVE_TAG_2D,
            &[
                BehaviorTaskField::string("Tag", true, None),
                target_field(),
                mode_field(),
                graph_2d_field(),
                BehaviorTaskField::asset_ref::<Montage2D>("Montage", false),
            ],
            |reader| TagConfig2D {
                tag: text(reader, "Tag"),
                target: reader.identifier("Target"),
                mode: Observation::read(reader),
            },
            |config| ObserveTag2D(config.clone()),
        ),
        NativeTaskType::of_configured(
            PLAY_MONTAGE_2D,
            &[
                BehaviorTaskField::asset_ref::<Montage2D>("Montage", true),
                target_field(),
                playback_field(false),
                BehaviorTaskField::float("Speed", false, 1.0),
                BehaviorTaskField::choice("Replacement", false, &["Reject", "BlendOut", "Cut"], Some("BlendOut")),
                completion_field(),
                on_exit_field(),
            ],
            |reader| MontageConfig2D {
                montage: reader.asset_ref::<Montage2D>("Montage").id(),
                target: reader.identifier("Target"),
                playback: reader.identifier("Playback"),
                speed: reader.float("Speed"),
                replacement: match reader.enum_name("Replacement").as_str() {
                    "Reject" => SlotReplacement::Reject,
                    "Cut" => SlotReplacement::Cut,
                    _ => SlotReplacement::BlendOut,
                },
                completion: Completion::read(reader),
                on_exit: read_stop(reader, "OnExit"),
            },
            |config| PlayMontage2D {
                config: *config,
                asset: None,
                run: None,
            },
        )
        .map(|declared| declared.with_write::<Animator2D>()),
        NativeTaskType::of_configured(
            PLAY_STATE_2D,
            &[
                BehaviorTaskField::identifier("Channel", true, 0),
                BehaviorTaskField::identifier("State", true, 0),
                target_field(),
                playback_field(false),
                BehaviorTaskField::float("FadeSeconds", false, 0.0),
                BehaviorTaskField::string("Curve", false, Some("Linear")),
                BehaviorTaskField::choice("Restart", false, &["Restart", "Continue"], Some("Restart")),
                BehaviorTaskField::choice("Sync", false, &SYNC, Some("None")),
                completion_field(),
                on_exit_field(),
                graph_2d_field(),
            ],
            |reader| StateConfig2D {
                channel: reader.identifier("Channel"),
                state: reader.identifier("State"),
                target: reader.identifier("Target"),
                playback: reader.identifier("Playback"),
                fade: reader.float("FadeSeconds"),
                curve: read_curve(reader),
                restart: match reader.enum_name("Restart").as_str() {
                    "Continue" => AnimationRestart::Continue,
                    _ => AnimationRestart::Restart,
                },
                sync: read_sync(reader),
                completion: Completion::read(reader),
                on_exit: read_stop(reader, "OnExit"),
            },
            |config| PlayState2D {
                config: *config,
                run: None,
            },
        )
        .map(|declared| declared.with_write::<Animator2D>()),
        NativeTaskType::of_configured(
            QUEUE_STATE_2D,
            &[
                playback_field(true),
                BehaviorTaskField::identifier("Channel", true, 0),
                BehaviorTaskField::identifier("State", true, 0),
                BehaviorTaskField::float("FadeSeconds", false, 0.0),
                BehaviorTaskField::string("Curve", false, Some("Linear")),
                BehaviorTaskField::float("EarlyFadeSeconds", false, 0.0),
                BehaviorTaskField::choice("Sync", false, &SYNC, Some("None")),
                completion_field(),
                on_exit_field(),
                graph_2d_field(),
            ],
            |reader| QueueConfig2D {
                playback: reader.identifier("Playback"),
                channel: reader.identifier("Channel"),
                state: reader.identifier("State"),
                fade: reader.float("FadeSeconds"),
                curve: read_curve(reader),
                early_fade: reader.float("EarlyFadeSeconds"),
                sync: read_sync(reader),
                completion: Completion::read(reader),
                on_exit: read_stop(reader, "OnExit"),
            },
            |config| QueueState2D {
                config: *config,
                run: None,
            },
        )
        .map(|declared| declared.with_write::<Animator2D>()),
    ]
    .map(|declared| declared.expect("the 2D graph task types declare valid fields"))
}
