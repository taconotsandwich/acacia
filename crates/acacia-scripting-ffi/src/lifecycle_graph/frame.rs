use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_app::Time;
use acacia_ecs::{Phase, Resource, World};
use acacia_script_time::time::TimeSnapshot;
use acacia_scripting_core::dispatch::ManagedScriptDispatchPacketFn;
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_packet::{
    DispatchPhaseEntry, PHASE_ENTRY_FLAG_INVOKE, PHASE_ENTRY_FLAG_START, ScriptDispatchPhase, ScriptStorageEpoch,
};

use crate::systems::index::{
    DispatchAttachmentKey, DispatchIndexKey, ScriptDispatchIndex, ensure_dispatch_index, refresh_indexed_phase_activity,
};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum ManagedLifecycleStage {
    Start,
    Update,
    FixedUpdate,
    LateUpdate,
}

impl ManagedLifecycleStage {
    pub(crate) const fn callback_bit(self) -> u16 {
        match self {
            Self::Start => CallbackMask::CB_START,
            Self::Update => CallbackMask::CB_UPDATE,
            Self::FixedUpdate => CallbackMask::CB_FIXED,
            Self::LateUpdate => CallbackMask::CB_LATE,
        }
    }

    pub(crate) const fn phase(self) -> Phase {
        match self {
            Self::Start | Self::Update => Phase::Update,
            Self::FixedUpdate => Phase::FixedUpdate,
            Self::LateUpdate => Phase::LateUpdate,
        }
    }

    pub(crate) const fn dispatch_phase(self) -> ScriptDispatchPhase {
        match self {
            Self::Start | Self::Update => ScriptDispatchPhase::Update,
            Self::FixedUpdate => ScriptDispatchPhase::FixedUpdate,
            Self::LateUpdate => ScriptDispatchPhase::LateUpdate,
        }
    }

    pub(crate) const fn code(self) -> u64 {
        match self {
            Self::Start => 1,
            Self::Update => 2,
            Self::FixedUpdate => 3,
            Self::LateUpdate => 4,
        }
    }
}

/// The `"game"` clock scale and pause a phase's declared callbacks set, which
/// the phase applies to `Time` when it finishes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ClockSets {
    pub(crate) scale: Option<f32>,
    pub(crate) paused: Option<bool>,
}

#[derive(Default)]
pub(crate) struct ManagedLifecycleFrame {
    callback: Option<ManagedScriptDispatchPacketFn>,
    storage_epoch: AtomicU64,
    delta_seconds: f32,
    time: TimeSnapshot,
    clock_sets: Mutex<ClockSets>,
    entries: HashMap<(ManagedLifecycleStage, ScriptTypeId), Arc<[DispatchPhaseEntry]>>,
    started: Vec<DispatchAttachmentKey>,
    cancelled: AtomicBool,
}

impl ManagedLifecycleFrame {
    pub(crate) fn callback(&self) -> Option<ManagedScriptDispatchPacketFn> {
        self.callback
    }

    pub(crate) fn storage_epoch(&self) -> u64 {
        self.storage_epoch.load(Ordering::Acquire)
    }

    pub(crate) fn set_storage_epoch(&self, storage_epoch: u64) {
        self.storage_epoch.store(storage_epoch, Ordering::Release);
    }

    /// The phase's snapshot, with the scale and pause its callbacks set so far.
    pub(crate) fn time(&self) -> TimeSnapshot {
        let sets = *self.clock_sets.lock().unwrap_or_else(PoisonError::into_inner);
        TimeSnapshot {
            scale: sets.scale.unwrap_or(self.time.scale),
            paused: sets.paused.unwrap_or(self.time.paused),
            ..self.time
        }
    }

    /// Records the scale and pause a callback changed from `given` to `left`.
    /// Of two callbacks that set the same one, the later wins.
    pub(crate) fn record_clock_sets(&self, given: TimeSnapshot, left: TimeSnapshot) {
        let scale = (left.scale.to_bits() != given.scale.to_bits()).then_some(left.scale);
        let paused = (left.paused != given.paused).then_some(left.paused);
        if scale.is_none() && paused.is_none() {
            return;
        }
        let mut sets = self.clock_sets.lock().unwrap_or_else(PoisonError::into_inner);
        sets.scale = scale.or(sets.scale);
        sets.paused = paused.or(sets.paused);
    }

    /// Puts `Time`'s scale and pause into the phase's snapshot, once a
    /// world-exclusive callback with no sets left pending may have changed them.
    pub(crate) fn set_clock(&mut self, scale: f32, paused: bool) {
        self.time.scale = scale;
        self.time.paused = paused;
    }

    /// Takes the sets recorded since the phase began or was last applied.
    pub(crate) fn take_clock_sets(&self) -> ClockSets {
        core::mem::take(&mut *self.clock_sets.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn delta_seconds(&self) -> f32 {
        self.delta_seconds
    }

    pub(crate) fn entries(
        &self,
        stage: ManagedLifecycleStage,
        script_type_id: ScriptTypeId,
    ) -> Option<&[DispatchPhaseEntry]> {
        self.entries.get(&(stage, script_type_id)).map(AsRef::as_ref)
    }

    pub(crate) fn started(&self) -> &[DispatchAttachmentKey] {
        &self.started
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

impl Resource for ManagedLifecycleFrame {}

pub(crate) fn prepare_lifecycle_frame(world: &mut World, phase: Phase) {
    let callback = world
        .get_resource::<acacia_scripting_core::ScriptDispatcher>()
        .and_then(|dispatcher| dispatcher.dispatch_packet);
    let mut frame = world.remove_resource::<ManagedLifecycleFrame>().unwrap_or_default();
    frame.callback = callback;
    frame.entries.clear();
    frame.started.clear();
    frame.cancelled.store(false, Ordering::Release);
    frame.take_clock_sets();
    frame.time = TimeSnapshot::from_time(&world.resource::<Time>());
    frame.delta_seconds = match phase {
        Phase::Update | Phase::LateUpdate => frame.time.delta_time,
        Phase::FixedUpdate => frame.time.fixed_delta_time,
        _ => 0.0,
    };
    let storage_epoch = if callback.is_some() {
        world
            .resource_mut::<ScriptStorageEpoch>()
            .claim_for_dispatch()
            .expect("managed lifecycle storage epoch exhausted")
            .value()
    } else {
        0
    };
    frame.set_storage_epoch(storage_epoch);

    if callback.is_some() && ensure_dispatch_index(world) && refresh_indexed_phase_activity(world) {
        match phase {
            Phase::Update => collect_update_entries(world, &mut frame),
            Phase::FixedUpdate => collect_tick_entries(world, &mut frame, ManagedLifecycleStage::FixedUpdate),
            Phase::LateUpdate => collect_tick_entries(world, &mut frame, ManagedLifecycleStage::LateUpdate),
            _ => {}
        }
    }
    world.insert_resource(frame);
}

fn collect_update_entries(world: &World, frame: &mut ManagedLifecycleFrame) {
    let index = world.resource::<ScriptDispatchIndex>();
    let mut grouped = HashMap::<(ManagedLifecycleStage, ScriptTypeId), Vec<DispatchPhaseEntry>>::new();
    for script in index.update_phase() {
        if !script.phase_active_in_hierarchy || script.enabled == 0 {
            continue;
        }
        let type_id = ScriptTypeId::from_raw_unchecked(script.script_type_id);
        let mask = CallbackMask(script.callback_mask);
        if script.started == 0 {
            frame.started.push(DispatchAttachmentKey {
                key: DispatchIndexKey {
                    entity: script.key.entity,
                    script_type_id: type_id,
                },
                attachment_identity: script.attachment_identity,
            });
            if mask.has(CallbackMask::CB_START) {
                grouped
                    .entry((ManagedLifecycleStage::Start, type_id))
                    .or_default()
                    .push(script.phase_entry(PHASE_ENTRY_FLAG_START));
            }
        }
        if mask.has(CallbackMask::CB_UPDATE) {
            grouped
                .entry((ManagedLifecycleStage::Update, type_id))
                .or_default()
                .push(script.phase_entry(PHASE_ENTRY_FLAG_INVOKE));
        }
    }
    frame
        .entries
        .extend(grouped.into_iter().map(|(key, entries)| (key, Arc::from(entries))));
}

fn collect_tick_entries(world: &World, frame: &mut ManagedLifecycleFrame, stage: ManagedLifecycleStage) {
    let index = world.resource::<ScriptDispatchIndex>();
    let mut grouped = HashMap::<ScriptTypeId, Vec<DispatchPhaseEntry>>::new();
    for script in index.tick_phase(stage.callback_bit()) {
        if !script.phase_active_in_hierarchy || script.enabled == 0 || script.started == 0 {
            continue;
        }
        grouped
            .entry(ScriptTypeId::from_raw_unchecked(script.script_type_id))
            .or_default()
            .push(script.phase_entry(PHASE_ENTRY_FLAG_INVOKE));
    }
    frame.entries.extend(
        grouped
            .into_iter()
            .map(|(type_id, entries)| ((stage, type_id), Arc::from(entries))),
    );
}
