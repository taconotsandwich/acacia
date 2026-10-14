use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use acacia_ecs::{Resource, World};

use super::{
    TweenRuntime,
    playback::{NodeContent, Playback},
    target::ResolvedTarget,
};
use crate::{TweenBindings, TweenClip, TweenError, TweenValue, handle::PlaybackLease, id::SlotId};

pub(crate) struct PreviewLease {
    abandoned: AtomicBool,
    restored: AtomicBool,
}

impl PreviewLease {
    #[cfg(feature = "ffi")]
    pub(crate) fn is_restored(&self) -> bool {
        self.restored.load(Ordering::Acquire)
    }
    #[cfg(feature = "ffi")]
    pub(crate) fn abandon(&self) {
        self.abandoned.store(true, Ordering::Release);
    }
}

struct PreviewEntry {
    lease: Arc<PreviewLease>,
    playback: Playback,
    originals: Vec<(ResolvedTarget, TweenValue)>,
}

impl PreviewEntry {
    fn restore_values(&self, world: &mut World) {
        // Every surviving binding is restored even if an earlier target died.
        // These are physical local fields, so parent order and reparenting do
        // not change what gets restored.
        for (target, value) in &self.originals {
            let _ = target.write(world, *value);
        }
    }
}

#[derive(Default)]
struct Previews(Vec<PreviewEntry>);
impl Resource for Previews {}
impl Drop for Previews {
    fn drop(&mut self) {
        for entry in &self.0 {
            entry.lease.restored.store(true, Ordering::Release);
        }
    }
}

/// Exclusive editor sampling session. Drop restores surviving target fields.
/// The borrowed world remains accessible for rendering and editor operations.
pub struct TweenPreview<'world> {
    world: &'world mut World,
    lease: Arc<PreviewLease>,
}

impl<'world> TweenPreview<'world> {
    pub fn begin(
        world: &'world mut World,
        clip: &TweenClip,
        bindings: &TweenBindings,
    ) -> Result<Self, TweenError> {
        let lease = begin(world, clip, bindings)?;
        Ok(Self { world, lease })
    }
    pub fn seek(&mut self, position_seconds: f64) -> Result<(), TweenError> {
        seek(self.world, &self.lease, position_seconds)
    }
    /// End preview and restore original values. Repeated calls are harmless.
    pub fn restore(&mut self) -> Result<(), TweenError> {
        restore(self.world, &self.lease)
    }
    pub fn dispose(&mut self) -> Result<(), TweenError> {
        self.restore()
    }
    pub fn world(&self) -> &World {
        self.world
    }
    pub fn world_mut(&mut self) -> &mut World {
        self.world
    }
}

impl Drop for TweenPreview<'_> {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

pub(crate) fn begin(
    world: &mut World,
    clip: &TweenClip,
    bindings: &TweenBindings,
) -> Result<Arc<PreviewLease>, TweenError> {
    super::session::ensure_creation_allowed(world)?;
    collect_abandoned(world);
    let mut playback = Playback::compile_mode(
        world,
        clip,
        bindings,
        Arc::new(PlaybackLease::new(
            0,
            SlotId::INVALID,
            clip.duration(),
            1.,
            crate::capacity::CallbackBudget::new(0),
        )),
        0,
        true,
    )?;
    check_conflicts(world, &playback)?;
    if world
        .get_resource_mut::<TweenRuntime>()
        .is_some_and(|runtime| {
            runtime
                .playbacks
                .iter_mut()
                .any(|(_, other)| playback.conflicts(other))
        })
    {
        return Err(TweenError::ConflictingTarget);
    }
    playback.prepare_targets(world)?;
    let mut originals = Vec::new();
    for node in &playback.nodes {
        if let NodeContent::Leaf { target, .. } = &node.content {
            let mut target = target.restoration_target(world)?;
            target.prepare(world)?;
            let original = target.read(world).map_err(|_| TweenError::MissingBinding)?;
            originals.push((target, original));
        }
    }
    let lease = Arc::new(PreviewLease {
        abandoned: AtomicBool::new(false),
        restored: AtomicBool::new(false),
    });
    if world.get_resource::<Previews>().is_none() {
        world.insert_resource(Previews::default());
    }
    world
        .get_resource_mut::<Previews>()
        .expect("initialized previews")
        .0
        .push(PreviewEntry {
            lease: lease.clone(),
            playback,
            originals,
        });
    Ok(lease)
}

pub(super) fn check_conflicts(world: &World, playback: &Playback) -> Result<(), TweenError> {
    if world.get_resource::<Previews>().is_some_and(|previews| {
        previews
            .0
            .iter()
            .any(|entry| playback.conflicts(&entry.playback))
    }) {
        Err(TweenError::ConflictingTarget)
    } else {
        Ok(())
    }
}

pub(crate) fn seek(
    world: &mut World,
    lease: &Arc<PreviewLease>,
    time: f64,
) -> Result<(), TweenError> {
    crate::error::validate_time(time)?;
    world
        .resource_scope::<Previews, _>(|world, previews| {
            let entry = previews
                .0
                .iter_mut()
                .find(|entry| Arc::ptr_eq(lease, &entry.lease))
                .ok_or(TweenError::InvalidHandle)?;
            entry.restore_values(world);
            if entry.playback.evaluate(world, time, false).is_err() {
                entry.restore_values(world);
                return Err(TweenError::MissingBinding);
            }
            Ok(())
        })
        .ok_or(TweenError::InvalidHandle)?
}

pub(crate) fn restore(world: &mut World, lease: &Arc<PreviewLease>) -> Result<(), TweenError> {
    if lease.restored.load(Ordering::Acquire) {
        return Ok(());
    }
    world
        .resource_scope::<Previews, _>(|world, previews| {
            let index = previews
                .0
                .iter()
                .position(|entry| Arc::ptr_eq(lease, &entry.lease))
                .ok_or(TweenError::InvalidHandle)?;
            let entry = previews.0.swap_remove(index);
            entry.restore_values(world);
            lease.restored.store(true, Ordering::Release);
            Ok(())
        })
        .ok_or(TweenError::InvalidHandle)?
}

pub(super) fn collect_abandoned(world: &mut World) {
    world.resource_scope::<Previews, _>(|world, previews| {
        previews.0.retain(|entry| {
            if !entry.lease.abandoned.load(Ordering::Acquire) {
                return true;
            }
            entry.restore_values(world);
            entry.lease.restored.store(true, Ordering::Release);
            false
        });
    });
}

pub(super) fn restore_all(world: &mut World) {
    world.resource_scope::<Previews, _>(|world, previews| {
        for entry in previews.0.drain(..) {
            entry.restore_values(world);
            entry.lease.restored.store(true, Ordering::Release);
        }
    });
}
