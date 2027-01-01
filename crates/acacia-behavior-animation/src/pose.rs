//! The pose tasks: play a montage or a pose state on an `Animator3D`, queue
//! a state after the one under a key, and observe a montage slot or a pose
//! tag.

use std::sync::Arc;

use acacia_animation_core::{
    AnimationFade, AnimationRestart, AnimationSync, FollowOnOptions, SlotReplacement, StateTarget,
};
use acacia_animation3d::Animator3D;
use acacia_animation3d::engine;
use acacia_animation3d::graph::node::AnimationGraph3D;
use acacia_animation3d::montage::Montage3D;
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

pub(crate) const OBSERVE_MONTAGE_SLOT: &str = "acacia.animation3d.observe-montage-slot";
pub(crate) const OBSERVE_TAG: &str = "acacia.animation3d.observe-tag";
pub(crate) const PLAY_MONTAGE: &str = "acacia.animation3d.play-montage";
pub(crate) const PLAY_STATE: &str = "acacia.animation3d.play-state";
pub(crate) const QUEUE_STATE: &str = "acacia.animation3d.queue-state";

pub(crate) const NO_ANIMATOR: &str = "The target has no Animator3D.";

pub(crate) const SYNC: [&str; 2] = ["None", "NormalizedTime"];

fn read_sync(reader: &BehaviorTaskConfigReader<'_>) -> AnimationSync {
    match reader.enum_name("Sync").as_str() {
        "NormalizedTime" => AnimationSync::NormalizedTime,
        _ => AnimationSync::None,
    }
}

/// The curve a `Curve` field names, or `None` for a name no curve has.
fn read_curve(reader: &BehaviorTaskConfigReader<'_>) -> Option<Ease> {
    Ease::from_name(&reader.string("Curve").unwrap_or_default())
}

/// The state a `State` index names on `channel`, or `None` once the
/// failure is logged.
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

/// `curve`, or `None` once the failure for a curve no name matched is
/// logged.
fn known_curve(task: &str, curve: Option<Ease>) -> Option<Ease> {
    if curve.is_none() {
        fail(task, TaskFailure::InvalidConfiguration, "Unknown Ease curve.");
    }
    curve
}

#[derive(Clone, Debug)]
struct SlotConfig {
    slot: Arc<str>,
    target: u32,
    mode: Observation,
}

/// Observes that a montage holds a slot.
struct ObserveMontageSlot(SlotConfig);

impl NativeTask for ObserveMontageSlot {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let SlotConfig { slot, target, mode } = &self.0;
        read_animator(
            context,
            OBSERVE_MONTAGE_SLOT,
            *target,
            NO_ANIMATOR,
            |animator: &Animator3D| engine::animator_is_montage_active(animator, slot),
        )
        .map_or(LayerStatus::Failure, |(_, active)| mode.answer(active))
    }
}

#[derive(Clone, Debug)]
struct TagConfig {
    tag: Arc<str>,
    target: u32,
    mode: Observation,
}

/// Observes that a pose tag is active.
struct ObserveTag(TagConfig);

impl NativeTask for ObserveTag {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let TagConfig { tag, target, mode } = &self.0;
        read_animator(context, OBSERVE_TAG, *target, NO_ANIMATOR, |animator: &Animator3D| {
            animator.is_tag_active(tag)
        })
        .map_or(LayerStatus::Failure, |(_, active)| mode.answer(active))
    }
}

#[derive(Clone, Copy, Debug)]
struct MontageConfig {
    montage: AssetId,
    target: u32,
    playback: u32,
    speed: f32,
    replacement: SlotReplacement,
    completion: Completion,
    on_exit: PlaybackStop,
}

/// Plays a montage on the animator once it loads, owned by the task.
struct PlayMontage {
    config: MontageConfig,
    asset: Option<Handle<Montage3D>>,
    run: Option<PlaybackRun>,
}

impl PlayMontage {
    fn start(&mut self, context: &mut NativeTaskContext<'_, '_>, montage: Arc<Montage3D>) -> LayerStatus {
        let config = self.config;
        let Some((entity, handle)) = read_animator(
            context,
            PLAY_MONTAGE,
            config.target,
            NO_ANIMATOR,
            engine::animator_issue_playback,
        ) else {
            return LayerStatus::Failure;
        };
        let mut run = PlaybackRun::new(PLAY_MONTAGE, config.playback, config.completion);
        let Some(owner) = run.claim(context) else {
            return LayerStatus::Failure;
        };
        let options = match engine::check_play_montage(config.speed, owner, config.replacement, config.on_exit) {
            Ok(options) => options,
            Err(error) => return fail(PLAY_MONTAGE, TaskFailure::InvalidConfiguration, &error.to_string()),
        };
        context.world().write::<Animator3D>(entity, move |animator| {
            engine::animator_play_montage_as(animator, handle, &montage, config.montage, options);
        });
        let status = run.begin(
            context,
            TaskPlayback {
                domain: Domain::Pose,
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
            PLAY_MONTAGE,
            TaskFailure::MissingAsset,
            &format!("Montage '{}' did not load.", self.config.montage),
        )
    }
}

impl NativeTask for PlayMontage {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        if let Some(run) = &mut self.run {
            return run.tick(context);
        }
        if self.asset.is_none() {
            self.asset = context
                .world()
                .resource::<AssetServer>()
                .map(|server| server.load::<Montage3D>(self.config.montage));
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
        // The animator keeps what it plays; this gives up the task's own handle.
        self.asset = None;
    }
}

#[derive(Clone, Copy, Debug)]
struct StateConfig {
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

/// Plays a pose state on the animator, owned by the task.
struct PlayState {
    config: StateConfig,
    run: Option<PlaybackRun>,
}

impl PlayState {
    fn start(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let config = self.config;
        let Some((entity, handle)) = read_animator(
            context,
            PLAY_STATE,
            config.target,
            NO_ANIMATOR,
            engine::animator_issue_playback,
        ) else {
            return LayerStatus::Failure;
        };
        let mut run = PlaybackRun::new(PLAY_STATE, config.playback, config.completion);
        let Some(owner) = run.claim(context) else {
            return LayerStatus::Failure;
        };
        let Some(target) = state_target(PLAY_STATE, config.channel, config.state) else {
            return LayerStatus::Failure;
        };
        let Some(curve) = known_curve(PLAY_STATE, config.curve) else {
            return LayerStatus::Failure;
        };
        let fade = AnimationFade {
            seconds: config.fade,
            curve,
        };
        let options = match acacia_animation_core::engine::check_play_state(fade, config.restart, config.sync, owner) {
            Ok(options) => options,
            Err(error) => return fail(PLAY_STATE, TaskFailure::InvalidConfiguration, &error.to_string()),
        };
        context.world().write::<Animator3D>(entity, move |animator| {
            engine::animator_play_state_as(animator, handle, target, options);
        });
        let status = run.begin(
            context,
            TaskPlayback {
                domain: Domain::Pose,
                entity,
                handle,
                owner,
            },
        );
        self.run = Some(run);
        status
    }
}

impl NativeTask for PlayState {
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
struct QueueConfig {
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

/// Queues a pose state to follow the playback under a key, under the same
/// owner, and runs it.
struct QueueState {
    config: QueueConfig,
    run: Option<PlaybackRun>,
}

impl QueueState {
    fn start(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let config = self.config;
        let key = config.playback;
        if key == 0 {
            return fail(QUEUE_STATE, TaskFailure::InvalidConfiguration, "No key to queue on.");
        }
        let (held, current) = {
            let keyed = keyed(context.state_mut(), key);
            (keyed.held_by_task, keyed.current)
        };
        if held {
            return fail(
                QUEUE_STATE,
                TaskFailure::PlaybackHeldByTask,
                "A running task holds this key's playback.",
            );
        }
        let Some(predecessor) = current else {
            return fail(
                QUEUE_STATE,
                TaskFailure::NoPlayback,
                &format!("Key {key} holds nothing to follow."),
            );
        };
        if predecessor.domain != Domain::Pose {
            return fail(
                QUEUE_STATE,
                TaskFailure::IncompatiblePlayback,
                &format!("Key {key} does not hold a pose state."),
            );
        }
        let Some(target) = state_target(QUEUE_STATE, config.channel, config.state) else {
            return LayerStatus::Failure;
        };
        let Some(curve) = known_curve(QUEUE_STATE, config.curve) else {
            return LayerStatus::Failure;
        };
        if let Err(error) = acacia_animation_core::engine::check_fade_seconds(config.fade)
            .and(acacia_animation_core::engine::check_fade_seconds(config.early_fade))
        {
            return fail(QUEUE_STATE, TaskFailure::InvalidConfiguration, &error.to_string());
        }
        let Some(handle) = read_entity(
            context,
            QUEUE_STATE,
            predecessor.entity,
            NO_ANIMATOR,
            engine::animator_issue_playback,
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
            .write::<Animator3D>(predecessor.entity, move |animator| {
                engine::animator_then_state_as(animator, handle, predecessor.handle, target, options);
            });
        let mut run = PlaybackRun::new(QUEUE_STATE, key, config.completion);
        let status = run.begin(context, TaskPlayback { handle, ..predecessor });
        self.run = Some(run);
        status
    }
}

impl NativeTask for QueueState {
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

/// The optional `Graph` field the editor reads a node's choices from.
pub(crate) fn graph_field() -> BehaviorTaskField {
    BehaviorTaskField::asset_ref::<AnimationGraph3D>("Graph", false)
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
            OBSERVE_MONTAGE_SLOT,
            &[
                BehaviorTaskField::string("Slot", true, None),
                target_field(),
                mode_field(),
                graph_field(),
                BehaviorTaskField::asset_ref::<Montage3D>("Montage", false),
            ],
            |reader| SlotConfig {
                slot: text(reader, "Slot"),
                target: reader.identifier("Target"),
                mode: Observation::read(reader),
            },
            |config| ObserveMontageSlot(config.clone()),
        ),
        NativeTaskType::of_configured(
            OBSERVE_TAG,
            &[
                BehaviorTaskField::string("Tag", true, None),
                target_field(),
                mode_field(),
                graph_field(),
                BehaviorTaskField::asset_ref::<Montage3D>("Montage", false),
            ],
            |reader| TagConfig {
                tag: text(reader, "Tag"),
                target: reader.identifier("Target"),
                mode: Observation::read(reader),
            },
            |config| ObserveTag(config.clone()),
        ),
        NativeTaskType::of_configured(
            PLAY_MONTAGE,
            &[
                BehaviorTaskField::asset_ref::<Montage3D>("Montage", true),
                target_field(),
                playback_field(false),
                BehaviorTaskField::float("Speed", false, 1.0),
                BehaviorTaskField::choice("Replacement", false, &["Reject", "BlendOut", "Cut"], Some("BlendOut")),
                completion_field(),
                on_exit_field(),
            ],
            |reader| MontageConfig {
                montage: reader.asset_ref::<Montage3D>("Montage").id(),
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
            |config| PlayMontage {
                config: *config,
                asset: None,
                run: None,
            },
        )
        .map(|declared| declared.with_write::<Animator3D>()),
        NativeTaskType::of_configured(
            PLAY_STATE,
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
                graph_field(),
            ],
            |reader| StateConfig {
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
            |config| PlayState {
                config: *config,
                run: None,
            },
        )
        .map(|declared| declared.with_write::<Animator3D>()),
        NativeTaskType::of_configured(
            QUEUE_STATE,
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
                graph_field(),
            ],
            |reader| QueueConfig {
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
            |config| QueueState {
                config: *config,
                run: None,
            },
        )
        .map(|declared| declared.with_write::<Animator3D>()),
    ]
    .map(|declared| declared.expect("the pose task types declare valid fields"))
}
