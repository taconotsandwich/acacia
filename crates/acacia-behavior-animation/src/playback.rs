//! What the animation tasks share: the failures they log, the targets they
//! resolve, the playbacks they keep under graph-local keys, the run of one
//! owned playback from its claim to its exit, and the two tasks that work on
//! whatever playback a key holds.

use std::collections::BTreeMap;

#[cfg(feature = "animation2d")]
use acacia_animation2d::{Animator2D, SpriteAnimator};
#[cfg(feature = "animation3d")]
use acacia_animation3d::Animator3D;
use acacia_behavior::LayerStatus;
use acacia_behavior::engine::{BehaviorTaskConfigReader, BehaviorTaskField};
use acacia_behavior::engine::{NativeTask, NativeTaskContext, NativeTaskSet, NativeTaskType, TaskWorld};
use acacia_behavior::script::{Blackboard, BlackboardKey};
use acacia_core::Entity;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStop};
use acacia_ecs::Component;

pub(crate) const STOP_PLAYBACK: &str = "acacia.animation.stop-playback";
pub(crate) const WAIT_FOR_PLAYBACK: &str = "acacia.animation.wait-for-playback";

/// Why an animation task failed, logged with its message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TaskFailure {
    /// The target is unbound or its entity is gone.
    InvalidTarget,
    /// The target has no animator of the task's kind.
    MissingAnimator,
    /// An asset the task plays did not load.
    MissingAsset,
    /// The key holds no playback.
    NoPlayback,
    /// The key holds a playback of another kind.
    #[cfg(any(feature = "animation2d", feature = "animation3d"))]
    IncompatiblePlayback,
    /// A running task holds the key's playback.
    PlaybackHeldByTask,
    /// The playback ended without completing.
    PlaybackEnded,
    /// The graph declares no parameter of the name.
    #[cfg(any(feature = "animation2d", feature = "animation3d"))]
    UnknownParameter,
    /// The parameter is of another kind.
    #[cfg(any(feature = "animation2d", feature = "animation3d"))]
    IncompatibleParameter,
    /// The node's configuration is one the animator refuses.
    InvalidConfiguration,
}

/// Logs `task`'s failure and answers it.
pub(crate) fn fail(task: &str, kind: TaskFailure, message: &str) -> LayerStatus {
    tracing::error!(task, kind = ?kind, "{message}");
    LayerStatus::Failure
}

/// What `read` reads of the `A` on `entity`, or `None` once the failure
/// is logged because the entity is gone or has no `A`.
pub(crate) fn read_entity<A: Component, R>(
    context: &NativeTaskContext<'_, '_>,
    task: &str,
    entity: Entity,
    missing: &str,
    read: impl FnOnce(&A) -> R,
) -> Option<R> {
    let world = context.world();
    if !world.is_alive(entity) {
        fail(task, TaskFailure::InvalidTarget, "The animator's entity is gone.");
        return None;
    }
    let Some(animator) = world.component::<A>(entity) else {
        fail(task, TaskFailure::MissingAnimator, missing);
        return None;
    };
    Some(read(&animator))
}

/// What `read` reads of the `A` on the entity a task's `Target` names,
/// with that entity, or `None` once the failure is logged.
pub(crate) fn read_animator<A: Component, R>(
    context: &NativeTaskContext<'_, '_>,
    task: &str,
    target: u32,
    missing: &str,
    read: impl FnOnce(&A) -> R,
) -> Option<(Entity, R)> {
    let Some(entity) = context.target(target) else {
        fail(
            task,
            TaskFailure::InvalidTarget,
            &format!("Animator target {target} is not bound."),
        );
        return None;
    };
    read_entity(context, task, entity, missing, read).map(|read| (entity, read))
}

/// A playback owner for one task's playbacks, apart from every other
/// brain's, or none in a world without native task types.
pub(crate) fn issue_owner(world: &TaskWorld<'_>) -> PlaybackOwner {
    world
        .resource::<NativeTaskSet>()
        .map_or(PlaybackOwner::NONE, |set| set.issue_owner())
}

/// What an observation does while its signal is off: fail at once or wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Observation {
    Check,
    Wait,
}

pub(crate) const OBSERVATION: [&str; 2] = ["Check", "Wait"];

impl Observation {
    pub(crate) fn read(reader: &BehaviorTaskConfigReader<'_>) -> Self {
        match reader.enum_name("Mode").as_str() {
            "Wait" => Self::Wait,
            _ => Self::Check,
        }
    }

    pub(crate) fn answer(self, signal: bool) -> LayerStatus {
        match (signal, self) {
            (true, _) => LayerStatus::Success,
            (false, Self::Wait) => LayerStatus::Running,
            (false, Self::Check) => LayerStatus::Failure,
        }
    }
}

/// When a playing task succeeds: when its playback completes, or as soon
/// as it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Completion {
    WhenFinished,
    WhenStarted,
}

pub(crate) const COMPLETION: [&str; 2] = ["WhenFinished", "WhenStarted"];

impl Completion {
    pub(crate) fn read(reader: &BehaviorTaskConfigReader<'_>) -> Self {
        match reader.enum_name("Completion").as_str() {
            "WhenStarted" => Self::WhenStarted,
            _ => Self::WhenFinished,
        }
    }
}

pub(crate) const PLAYBACK_STOP: [&str; 2] = ["BlendOut", "Immediate"];

/// The stop choice field `field` names.
pub(crate) fn read_stop(reader: &BehaviorTaskConfigReader<'_>, field: &str) -> PlaybackStop {
    match reader.enum_name(field).as_str() {
        "Immediate" => PlaybackStop::Immediate,
        _ => PlaybackStop::BlendOut,
    }
}

/// Which animator a task's playback runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Domain {
    #[cfg(feature = "animation2d")]
    Sprite,
    #[cfg(feature = "animation2d")]
    Skeletal2D,
    #[cfg(feature = "animation3d")]
    Pose,
}

/// One playback a task started: where it runs, its handle and the owner it
/// was issued under, or `PlaybackOwner::NONE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TaskPlayback {
    pub(crate) domain: Domain,
    pub(crate) entity: Entity,
    pub(crate) handle: PlaybackHandle,
    pub(crate) owner: PlaybackOwner,
}

impl TaskPlayback {
    /// The playback's result; `TargetLost` once its animator is gone.
    fn result(&self, world: &TaskWorld<'_>) -> PlaybackResult {
        match self.domain {
            #[cfg(feature = "animation2d")]
            Domain::Sprite => world
                .component::<SpriteAnimator>(self.entity)
                .map_or(PlaybackResult::TargetLost, |animator| {
                    animator.query_playback(self.handle).result
                }),
            #[cfg(feature = "animation2d")]
            Domain::Skeletal2D => world
                .component::<Animator2D>(self.entity)
                .map_or(PlaybackResult::TargetLost, |animator| {
                    animator.query_playback(self.handle).result
                }),
            #[cfg(feature = "animation3d")]
            Domain::Pose => world
                .component::<Animator3D>(self.entity)
                .map_or(PlaybackResult::TargetLost, |animator| {
                    animator.query_playback(self.handle).result
                }),
        }
    }

    /// Why a playback that reads `TargetLost` failed: an animator still there
    /// lost its clip.
    fn lost(&self, world: &TaskWorld<'_>) -> TaskFailure {
        match self.domain {
            #[cfg(feature = "animation2d")]
            Domain::Sprite => {
                if world.component::<SpriteAnimator>(self.entity).is_some() {
                    TaskFailure::MissingAsset
                } else {
                    TaskFailure::PlaybackEnded
                }
            }
            #[cfg(feature = "animation2d")]
            Domain::Skeletal2D => {
                if world.component::<Animator2D>(self.entity).is_some() {
                    TaskFailure::MissingAsset
                } else {
                    TaskFailure::PlaybackEnded
                }
            }
            #[cfg(feature = "animation3d")]
            Domain::Pose => {
                let _ = world;
                TaskFailure::PlaybackEnded
            }
        }
    }

    /// Ends the playback. A sprite playback always stops where it is.
    fn stop(&self, world: &TaskWorld<'_>, stop: PlaybackStop) {
        let handle = self.handle;
        match self.domain {
            #[cfg(feature = "animation2d")]
            Domain::Sprite => {
                let _ = stop;
                world.write::<SpriteAnimator>(self.entity, move |animator| animator.stop_playback(handle));
            }
            #[cfg(feature = "animation2d")]
            Domain::Skeletal2D => {
                world.write::<Animator2D>(self.entity, move |animator| animator.stop_playback(handle, stop));
            }
            #[cfg(feature = "animation3d")]
            Domain::Pose => {
                world.write::<Animator3D>(self.entity, move |animator| animator.stop_playback(handle, stop));
            }
        }
    }

    /// Gives up the playback: through its owner, which also ends what the
    /// owner still plays, or by its handle when it has none.
    fn release(&self, world: &TaskWorld<'_>) {
        let (handle, owner) = (self.handle, self.owner);
        match self.domain {
            #[cfg(feature = "animation2d")]
            Domain::Sprite => world.write::<SpriteAnimator>(self.entity, move |animator| {
                if owner == PlaybackOwner::NONE {
                    animator.release_playback(handle);
                } else {
                    animator.release_owner(owner);
                }
            }),
            #[cfg(feature = "animation2d")]
            Domain::Skeletal2D => world.write::<Animator2D>(self.entity, move |animator| {
                if owner == PlaybackOwner::NONE {
                    animator.release_playback(handle);
                } else {
                    animator.release_owner(owner, PlaybackStop::Immediate);
                }
            }),
            #[cfg(feature = "animation3d")]
            Domain::Pose => world.write::<Animator3D>(self.entity, move |animator| {
                if owner == PlaybackOwner::NONE {
                    animator.release_playback(handle);
                } else {
                    animator.release_owner(owner);
                }
            }),
        }
    }
}

/// What one playback key holds: the playback last started under it, the
/// result last read of it, and whether a running task holds it.
#[derive(Debug)]
pub(crate) struct KeyedPlayback {
    pub(crate) current: Option<TaskPlayback>,
    last: PlaybackResult,
    pub(crate) held_by_task: bool,
}

impl Default for KeyedPlayback {
    fn default() -> Self {
        Self {
            current: None,
            last: PlaybackResult::Unknown,
            held_by_task: false,
        }
    }
}

impl KeyedPlayback {
    fn hold(&mut self, playback: TaskPlayback) {
        self.current = Some(playback);
        self.last = PlaybackResult::Active;
    }

    /// The key's result. Once a playback ends, its result stays until the
    /// key holds another.
    pub(crate) fn read(&mut self, world: &TaskWorld<'_>) -> PlaybackResult {
        if let Some(current) = &self.current
            && self.last == PlaybackResult::Active
        {
            self.last = current.result(world);
        }
        self.last
    }

    /// Stops the key's playback while it is active; it then reads
    /// `Cancelled`.
    fn stop_current(&mut self, world: &TaskWorld<'_>, stop: PlaybackStop) {
        if self.read(world) != PlaybackResult::Active {
            return;
        }
        if let Some(current) = &self.current {
            current.stop(world, stop);
        }
        self.last = PlaybackResult::Cancelled;
    }

    /// Releases the key's playback and frees the key. Its last result stays.
    fn release_current(&mut self, world: &TaskWorld<'_>) {
        self.held_by_task = false;
        if let Some(current) = self.current.take() {
            current.release(world);
        }
    }
}

/// Every key's playback, in the state the brain's native tasks share.
const PLAYBACKS: BlackboardKey<BTreeMap<u32, KeyedPlayback>> = BlackboardKey::new("acacia.animation.playbacks");

/// What `key` holds, empty until a task starts a playback under it.
pub(crate) fn keyed(state: &mut Blackboard, key: u32) -> &mut KeyedPlayback {
    if !state.has(PLAYBACKS) {
        state.set(PLAYBACKS, BTreeMap::new());
    }
    state
        .get_mut(PLAYBACKS)
        .expect("the playbacks were just set")
        .entry(key)
        .or_default()
}

/// One owned playback a task runs: claimed under its key, begun, ticked
/// until it ends, and stopped and released at exit while the task holds it.
/// A task with no key keeps its playback to itself.
#[derive(Debug)]
pub(crate) struct PlaybackRun {
    task: &'static str,
    key: u32,
    completion: Completion,
    unnamed: KeyedPlayback,
    holds: bool,
}

impl PlaybackRun {
    pub(crate) fn new(task: &'static str, key: u32, completion: Completion) -> Self {
        Self {
            task,
            key,
            completion,
            unnamed: KeyedPlayback::default(),
            holds: false,
        }
    }

    fn slot<'s>(unnamed: &'s mut KeyedPlayback, key: u32, state: &'s mut Blackboard) -> &'s mut KeyedPlayback {
        if key == 0 { unnamed } else { keyed(state, key) }
    }

    /// Frees the key for a new playback, or `None` once the failure is
    /// logged because a running task holds it. The owner to play under is
    /// issued when the key or the task will read the playback later.
    pub(crate) fn claim(&mut self, context: &mut NativeTaskContext<'_, '_>) -> Option<PlaybackOwner> {
        let world = context.world();
        let keyed = Self::slot(&mut self.unnamed, self.key, context.state_mut());
        if keyed.held_by_task {
            fail(
                self.task,
                TaskFailure::PlaybackHeldByTask,
                "A running task holds this key's playback.",
            );
            return None;
        }
        keyed.release_current(world);
        Some(if self.key != 0 || self.completion == Completion::WhenFinished {
            issue_owner(world)
        } else {
            PlaybackOwner::NONE
        })
    }

    /// Holds `playback` under the key and answers the first tick.
    pub(crate) fn begin(&mut self, context: &mut NativeTaskContext<'_, '_>, playback: TaskPlayback) -> LayerStatus {
        let world = context.world();
        let keyed = Self::slot(&mut self.unnamed, self.key, context.state_mut());
        keyed.hold(playback);
        if self.completion == Completion::WhenFinished {
            keyed.held_by_task = true;
            self.holds = true;
            return self.tick(context);
        }
        if keyed.read(world) == PlaybackResult::Rejected {
            keyed.release_current(world);
            return fail(
                self.task,
                TaskFailure::PlaybackEnded,
                "The animator rejected the playback.",
            );
        }
        // With no key to read it from, nothing would ever claim this result.
        if self.key == 0 {
            keyed.release_current(world);
        }
        LayerStatus::Success
    }

    /// Running while the playback is active, success once it completes.
    pub(crate) fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let world = context.world();
        let keyed = Self::slot(&mut self.unnamed, self.key, context.state_mut());
        let result = keyed.read(world);
        match result {
            PlaybackResult::Active => LayerStatus::Running,
            PlaybackResult::Completed => LayerStatus::Success,
            _ => {
                let kind = match (&keyed.current, result) {
                    (Some(current), PlaybackResult::TargetLost) => current.lost(world),
                    _ => TaskFailure::PlaybackEnded,
                };
                fail(self.task, kind, &format!("The playback ended with {result:?}."))
            }
        }
    }

    /// Stops and releases the playback the task still holds.
    pub(crate) fn exit(&mut self, context: &mut NativeTaskContext<'_, '_>, stop: PlaybackStop) {
        if !self.holds {
            return;
        }
        self.holds = false;
        let world = context.world();
        let keyed = Self::slot(&mut self.unnamed, self.key, context.state_mut());
        keyed.stop_current(world, stop);
        keyed.release_current(world);
    }
}

#[derive(Clone, Copy, Debug)]
struct StopConfig {
    playback: u32,
    stop: PlaybackStop,
}

/// Stops the playback under a key and, unless a running task holds it,
/// releases it.
struct StopPlayback(StopConfig);

impl NativeTask for StopPlayback {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let StopConfig { playback, stop } = self.0;
        if playback == 0 {
            return fail(STOP_PLAYBACK, TaskFailure::InvalidConfiguration, "No key to stop.");
        }
        let world = context.world();
        let keyed = keyed(context.state_mut(), playback);
        keyed.stop_current(world, stop);
        if !keyed.held_by_task {
            keyed.release_current(world);
        }
        LayerStatus::Success
    }
}

#[derive(Clone, Copy, Debug)]
struct WaitConfig {
    playback: u32,
    until_ended: bool,
}

/// Waits for the playback under a key to end, and succeeds when it
/// completed or, with `Until` Ended, however it ended.
struct WaitForPlayback(WaitConfig);

impl NativeTask for WaitForPlayback {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let WaitConfig { playback, until_ended } = self.0;
        if playback == 0 {
            return fail(
                WAIT_FOR_PLAYBACK,
                TaskFailure::InvalidConfiguration,
                "No key to wait on.",
            );
        }
        let world = context.world();
        let keyed = keyed(context.state_mut(), playback);
        let result = keyed.read(world);
        match result {
            PlaybackResult::Unknown => {
                return fail(
                    WAIT_FOR_PLAYBACK,
                    TaskFailure::NoPlayback,
                    &format!("Key {playback} holds no playback."),
                );
            }
            PlaybackResult::Active => return LayerStatus::Running,
            _ => {}
        }
        if !keyed.held_by_task {
            keyed.release_current(world);
        }
        if result == PlaybackResult::Completed || until_ended {
            LayerStatus::Success
        } else {
            fail(
                WAIT_FOR_PLAYBACK,
                TaskFailure::PlaybackEnded,
                &format!("The playback ended with {result:?}."),
            )
        }
    }
}

/// The `Playback` key field, required or free.
pub(crate) fn playback_field(required: bool) -> BehaviorTaskField {
    BehaviorTaskField::identifier("Playback", required, 0)
}

/// The `Target` field; zero names the brain's owner.
pub(crate) fn target_field() -> BehaviorTaskField {
    BehaviorTaskField::identifier("Target", false, 0)
}

/// Declares that a task writes every animator this build has.
pub(crate) fn writes_animators(declared: NativeTaskType) -> NativeTaskType {
    #[cfg(feature = "animation2d")]
    let declared = declared.with_write::<SpriteAnimator>().with_write::<Animator2D>();
    #[cfg(feature = "animation3d")]
    let declared = declared.with_write::<Animator3D>();
    declared
}

pub(crate) fn task_types() -> [NativeTaskType; 2] {
    [
        NativeTaskType::of_configured(
            STOP_PLAYBACK,
            &[
                playback_field(true),
                BehaviorTaskField::choice("Stop", false, &PLAYBACK_STOP, Some("BlendOut")),
            ],
            |reader| StopConfig {
                playback: reader.identifier("Playback"),
                stop: read_stop(reader, "Stop"),
            },
            |config| StopPlayback(*config),
        ),
        NativeTaskType::of_configured(
            WAIT_FOR_PLAYBACK,
            &[
                playback_field(true),
                BehaviorTaskField::choice("Until", false, &["Completed", "Ended"], Some("Completed")),
            ],
            |reader| WaitConfig {
                playback: reader.identifier("Playback"),
                until_ended: reader.enum_name("Until") == "Ended",
            },
            |config| WaitForPlayback(*config),
        ),
    ]
    .map(|declared| writes_animators(declared.expect("the playback task types declare valid fields")))
}
