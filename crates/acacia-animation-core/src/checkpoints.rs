//! Owned animation checkpoints a script captures at the end of an update and
//! restores before the next simulation update.
//!
//! The world's [`AnimationCheckpoints`] resource holds the store behind a trait
//! object the host image builds, so a script in a plugin image that requests,
//! polls or releases a checkpoint runs the host's code: the entries hold loader
//! handles, which only the host may clone or drop.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use acacia_core::Entity;
use acacia_ecs::{Resource, World};

/// Why a checkpoint could not be captured, polled or restored.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AnimationCheckpointError {
    /// The node is dead or carries no animator.
    #[error("the node has no Animator3D")]
    MissingAnimator,
    /// The world has no checkpoint store: no script host installed one.
    #[error("the world keeps no animation checkpoints")]
    NoCheckpointStore,
    /// The world that held the checkpoint is gone.
    #[error("the world that held the animation checkpoint is gone")]
    WorldDropped,
    /// A capture or restore is still waiting for its update boundary.
    #[error("the animation checkpoint is waiting for its update boundary")]
    Pending,
    /// The capture at the end of the update was rejected.
    #[error("animation checkpoint capture was rejected: {0}")]
    CaptureRejected(String),
    /// The restore before the simulation update was rejected; the animator was
    /// left as it was.
    #[error("animation checkpoint restore was rejected: {0}")]
    RestoreRejected(String),
}

/// Captured animation state for one animator entity, owned by the host's
/// [`AnimationCheckpoints`] store until the checkpoint handle is dropped.
/// Implementations hold any primary asset residency pins as fields so dropping
/// the boxed trait object releases them in the host image.
pub trait CapturedCheckpoint: Send + Sync {
    /// Validate and restore this captured animation state into `world`.
    fn restore(&mut self, world: &mut World) -> Result<(), String>;
}

/// Host capture hook registered in [`CheckpointDomains`] by an animation
/// runtime plugin under a `u64` domain key.
pub type CheckpointCaptureFn = fn(&World, Entity) -> Result<Box<dyn CapturedCheckpoint>, String>;

/// Host registry mapping `u64` animation domain keys to their checkpoint
/// capture hooks. Installed by animation runtime plugins without creating an
/// [`AnimationCheckpoints`] store, so worlds without a script host still report
/// [`AnimationCheckpointError::NoCheckpointStore`].
#[derive(Default)]
pub struct CheckpointDomains {
    domains: BTreeMap<u64, CheckpointCaptureFn>,
}

impl Resource for CheckpointDomains {}

impl CheckpointDomains {
    pub(crate) fn insert(&mut self, domain: u64, capture: CheckpointCaptureFn) {
        self.domains.insert(domain, capture);
    }

    pub(crate) fn get(&self, domain: u64) -> Option<CheckpointCaptureFn> {
        self.domains.get(&domain).copied()
    }
}

/// An owned checkpoint of one animator. It holds animation-only state and the
/// residency pins of its assets until it is dropped, and never managed
/// gameplay, event queues, parent transforms or the physics world.
#[derive(Debug)]
pub struct AnimationCheckpoint {
    store: Weak<dyn CheckpointStore>,
    id: u64,
}

impl AnimationCheckpoint {
    /// `false` while the capture or a restore waits for its update boundary;
    /// the error when the last one was rejected.
    pub fn is_ready(&self) -> Result<bool, AnimationCheckpointError> {
        self.store()?.is_ready(self.id)
    }

    /// Queue a restore before the next simulation update; poll
    /// [`is_ready`](Self::is_ready) for its result. Restore the rest of the
    /// simulation to the same boundary first. Replayed animation tags are
    /// emitted again, and a changed entity, skeleton or asset revision rejects
    /// the restore.
    pub fn request_restore(&self) -> Result<(), AnimationCheckpointError> {
        self.store()?.request_restore(self.id)
    }

    fn store(&self) -> Result<Arc<dyn CheckpointStore>, AnimationCheckpointError> {
        self.store.upgrade().ok_or(AnimationCheckpointError::WorldDropped)
    }
}

impl Drop for AnimationCheckpoint {
    fn drop(&mut self) {
        if let Some(store) = self.store.upgrade() {
            store.release(self.id);
        }
    }
}

/// The world's animation checkpoints: the resource
/// [`install`](crate::engine::checkpoints::install) adds for a script host.
pub struct AnimationCheckpoints(Arc<dyn CheckpointStore>);

impl Resource for AnimationCheckpoints {}

impl Default for AnimationCheckpoints {
    fn default() -> Self {
        Self::new()
    }
}

impl AnimationCheckpoints {
    /// An empty store, built in the image that runs its systems.
    pub fn new() -> Self {
        Self(Arc::new(Store::default()))
    }

    /// Queue a capture of `entity` under `domain` at the end of this update.
    pub(crate) fn request_domain(&self, entity: Entity, domain: u64) -> AnimationCheckpoint {
        AnimationCheckpoint {
            store: Arc::downgrade(&self.0),
            id: self.0.request_capture(entity, domain),
        }
    }
}

/// The store as a script reaches it, through the vtable of the image that
/// built it.
trait CheckpointStore: Send + Sync {
    fn request_capture(&self, entity: Entity, domain: u64) -> u64;
    fn is_ready(&self, id: u64) -> Result<bool, AnimationCheckpointError>;
    fn request_restore(&self, id: u64) -> Result<(), AnimationCheckpointError>;
    fn release(&self, id: u64);
    fn process(&self, world: &mut World, phase: Pending);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pending {
    Capture,
    Restore,
    None,
}

struct Entry {
    entity: Entity,
    domain: u64,
    captured: Option<Box<dyn CapturedCheckpoint>>,
    pending: Pending,
    error: Option<AnimationCheckpointError>,
}

#[derive(Default)]
struct Entries {
    next: u64,
    entries: BTreeMap<u64, Entry>,
}

#[derive(Default)]
struct Store(Mutex<Entries>);

impl Store {
    fn entries(&self) -> MutexGuard<'_, Entries> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

impl CheckpointStore for Store {
    fn request_capture(&self, entity: Entity, domain: u64) -> u64 {
        let mut entries = self.entries();
        entries.next += 1;
        let id = entries.next;
        entries.entries.insert(
            id,
            Entry {
                entity,
                domain,
                captured: None,
                pending: Pending::Capture,
                error: None,
            },
        );
        id
    }

    fn is_ready(&self, id: u64) -> Result<bool, AnimationCheckpointError> {
        let entries = self.entries();
        let entry = &entries.entries[&id];
        if entry.pending != Pending::None {
            return Ok(false);
        }
        entry.error.clone().map_or(Ok(true), Err)
    }

    fn request_restore(&self, id: u64) -> Result<(), AnimationCheckpointError> {
        let mut entries = self.entries();
        let entry = entries.entries.get_mut(&id).expect("a live handle keeps its entry");
        if entry.pending != Pending::None {
            return Err(AnimationCheckpointError::Pending);
        }
        if entry.captured.is_none() {
            return Err(entry
                .error
                .clone()
                .expect("an entry with no pending capture and no state records why"));
        }
        entry.error = None;
        entry.pending = Pending::Restore;
        Ok(())
    }

    fn release(&self, id: u64) {
        let released = self.entries().entries.remove(&id);
        drop(released);
    }

    fn process(&self, world: &mut World, phase: Pending) {
        let mut entries = self.entries();
        for entry in entries.entries.values_mut().filter(|entry| entry.pending == phase) {
            entry.pending = Pending::None;
            entry.error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(world, entry, phase)))
                .unwrap_or_else(|_| Err(rejected(phase, "the checkpoint operation panicked".into())))
                .err();
        }
    }
}

fn rejected(phase: Pending, reason: String) -> AnimationCheckpointError {
    if phase == Pending::Capture {
        AnimationCheckpointError::CaptureRejected(reason)
    } else {
        AnimationCheckpointError::RestoreRejected(reason)
    }
}

fn run(world: &mut World, entry: &mut Entry, phase: Pending) -> Result<(), AnimationCheckpointError> {
    if phase == Pending::Capture {
        let capture = world
            .get_resource::<CheckpointDomains>()
            .and_then(|domains| domains.get(entry.domain))
            .ok_or_else(|| rejected(phase, "animation checkpoint domain is not installed".into()))?;
        entry.captured = Some(capture(world, entry.entity).map_err(|reason| rejected(phase, reason))?);
        return Ok(());
    }
    entry
        .captured
        .as_mut()
        .expect("a restore is queued only for a captured checkpoint")
        .restore(world)
        .map_err(|reason| rejected(phase, reason))
}

/// Run every checkpoint operation of `phase` the world's store has queued.
pub(crate) fn process_pending(world: &mut World, phase: Pending) {
    let Some(store) = world
        .get_resource::<AnimationCheckpoints>()
        .map(|checkpoints| Arc::clone(&checkpoints.0))
    else {
        return;
    };
    store.process(world, phase);
}
