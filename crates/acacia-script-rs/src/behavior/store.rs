use super::pump::{BehaviorPhase, BehaviorTick};
use super::{BehaviorInput, WaitCondition};
use crate::NativeScriptStates;
use acacia_core::__private::sync::Mutex;
use acacia_ecs::{
    Component, ComponentTypeId, Disabled, DisabledByParent, Entity, World, WorldAccess,
};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorFault {
    Panicked,
    StepBudgetExceeded,
    MissingImplementation,
    InvalidWait,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorStatus {
    Running,
    Completed,
    Cancelled,
    Faulted(BehaviorFault),
}

#[derive(Clone)]
pub struct BehaviorHandle {
    state: Arc<AtomicU8>,
    attachment: Arc<AtomicBool>,
}
impl BehaviorHandle {
    pub fn cancel(&self) {
        let _ = self
            .state
            .compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire);
    }
    pub fn status(&self) -> BehaviorStatus {
        match self.state.load(Ordering::Acquire) {
            1 => BehaviorStatus::Completed,
            3 => BehaviorStatus::Faulted(BehaviorFault::Panicked),
            4 => BehaviorStatus::Faulted(BehaviorFault::StepBudgetExceeded),
            5 => BehaviorStatus::Faulted(BehaviorFault::MissingImplementation),
            6 => BehaviorStatus::Faulted(BehaviorFault::InvalidWait),
            0 if self.attachment.load(Ordering::Acquire) => BehaviorStatus::Running,
            _ => BehaviorStatus::Cancelled,
        }
    }
    pub fn is_finished(&self) -> bool {
        self.status() != BehaviorStatus::Running
    }
    pub(super) fn fault(&self, fault: BehaviorFault) {
        self.state.store(
            match fault {
                BehaviorFault::Panicked => 3,
                BehaviorFault::StepBudgetExceeded => 4,
                BehaviorFault::MissingImplementation => 5,
                BehaviorFault::InvalidWait => 6,
            },
            Ordering::Release,
        );
    }
    pub(super) fn complete(&self) {
        let _ = self
            .state
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire);
    }
}

pub(super) struct WaitRecord {
    pub condition: WaitCondition,
    started: BehaviorTick,
    last_frame: u64,
}
impl WaitRecord {
    pub fn new(condition: WaitCondition, tick: BehaviorTick) -> Self {
        Self {
            condition,
            started: tick,
            last_frame: tick.frame,
        }
    }
    pub fn advance(&mut self, tick: BehaviorTick, delta: f32) -> Result<bool, BehaviorFault> {
        Ok(match &mut self.condition {
            WaitCondition::Seconds(remaining) => {
                if !remaining.is_finite() || *remaining < 0.0 {
                    return Err(BehaviorFault::InvalidWait);
                }
                if tick.phase != BehaviorPhase::Update || tick.frame == self.last_frame {
                    return Ok(false);
                }
                if !delta.is_finite() || delta < 0.0 {
                    return Err(BehaviorFault::InvalidWait);
                }
                self.last_frame = tick.frame;
                *remaining -= f64::from(delta);
                *remaining <= 0.0
            }
            WaitCondition::Phase(phase) => {
                tick.phase == *phase
                    && if *phase == BehaviorPhase::Update {
                        tick.frame > self.started.frame
                    } else {
                        tick.ordinal > self.started.ordinal
                    }
            }
        })
    }
}

pub(super) struct BehaviorTask {
    pub owner: ComponentTypeId,
    pub sequence: u64,
    pub handle: BehaviorHandle,
    pub admission: Option<u64>,
    pub wait: Option<WaitRecord>,
    pub ready: bool,
    pub active: bool,
    pub input: BehaviorInput,
}
impl Drop for BehaviorTask {
    fn drop(&mut self) {
        self.handle.cancel();
    }
}

#[derive(Default)]
struct Store {
    tasks: Vec<BehaviorTask>,
    attachments: Vec<(ComponentTypeId, Arc<AtomicBool>, Option<BehaviorHandle>)>,
    next_sequence: u64,
}

/// Runtime scheduling data for the typed script state on this entity. Exactly
/// one execution may run per attached script instance. Clones start inactive.
#[derive(Default)]
pub struct Behaviors {
    store: Mutex<Store>,
}
impl Component for Behaviors {
    fn name() -> &'static str {
        "acacia_script_rs::Behaviors"
    }
}
impl Clone for Behaviors {
    fn clone(&self) -> Self {
        Self::default()
    }
}

pub struct BehaviorSnapshot {
    pub owner: ComponentTypeId,
    pub sequence: u64,
    pub status: BehaviorStatus,
    pub active: bool,
    pub ready: bool,
    pub wait: Option<WaitCondition>,
}

impl Behaviors {
    pub fn register(world: &mut World) -> ComponentTypeId {
        world.register_clonable_component::<Self>(Self::name())
    }
    pub fn start(&self, owner: ComponentTypeId) -> BehaviorHandle {
        let mut store = self.store.lock();
        store.tasks.retain(|task| !task.handle.is_finished());
        assert!(
            !store.tasks.iter().any(|task| task.owner == owner),
            "a behavior already runs on this script instance"
        );
        let attachment = match store.attachments.iter().find(|(cid, _, _)| *cid == owner) {
            Some((_, token, running)) => {
                assert!(
                    running.as_ref().is_none_or(BehaviorHandle::is_finished),
                    "a behavior already runs on this script instance"
                );
                token.clone()
            }
            None => {
                let token = Arc::new(AtomicBool::new(true));
                store.attachments.push((owner, token.clone(), None));
                token
            }
        };
        let handle = BehaviorHandle {
            state: Arc::new(AtomicU8::new(0)),
            attachment,
        };
        store
            .attachments
            .iter_mut()
            .find(|(cid, _, _)| *cid == owner)
            .unwrap()
            .2 = Some(handle.clone());
        let sequence = store.next_sequence;
        store.next_sequence = sequence
            .checked_add(1)
            .expect("behavior sequence exhausted");
        store.tasks.push(BehaviorTask {
            owner,
            sequence,
            handle: handle.clone(),
            admission: None,
            wait: None,
            ready: true,
            active: true,
            input: BehaviorInput::default(),
        });
        handle
    }
    pub fn snapshots(&self) -> Vec<BehaviorSnapshot> {
        self.store
            .lock()
            .tasks
            .iter()
            .map(|task| BehaviorSnapshot {
                owner: task.owner,
                sequence: task.sequence,
                status: task.handle.status(),
                active: task.active,
                ready: task.ready,
                wait: task.wait.as_ref().map(|wait| wait.condition),
            })
            .collect()
    }
    pub fn len(&self) -> usize {
        self.store.lock().tasks.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub(super) fn prepare(
        &self,
        world: WorldAccess<'_>,
        entity: Entity,
        tick: BehaviorTick,
        delta: f32,
    ) -> Vec<BehaviorTask> {
        let mut store = self.store.lock();
        for task in &mut store.tasks {
            if !world.has_component_by_id(entity, task.owner) {
                task.handle.cancel();
            }
            task.active = world.is_alive(entity)
                && !world.has_component_by_id(entity, ComponentTypeId::of::<Disabled>())
                && !world
                    .get_component::<DisabledByParent>(entity)
                    .is_some_and(|gate| gate.0)
                && world
                    .get_resource::<NativeScriptStates>()
                    .is_none_or(|states| states.is_enabled(entity, task.owner));
            if task.active && !task.handle.is_finished() {
                if let Some(wait) = &mut task.wait {
                    match wait.advance(tick, delta) {
                        Ok(true) => {
                            task.wait = None;
                            task.ready = true;
                        }
                        Ok(false) => {}
                        Err(fault) => task.handle.fault(fault),
                    }
                }
            }
        }
        store
            .tasks
            .extract_if(.., |task| {
                task.handle.is_finished() || (task.active && task.ready)
            })
            .collect()
    }
    pub(super) fn restore(&self, task: BehaviorTask) {
        if !task.handle.is_finished() {
            self.store.lock().tasks.push(task);
        }
    }
    pub(super) fn deliver(
        &self,
        owner: ComponentTypeId,
        handle: &BehaviorHandle,
        input: BehaviorInput,
    ) {
        if let Some(task) = self
            .store
            .lock()
            .tasks
            .iter_mut()
            .find(|task| task.owner == owner && Arc::ptr_eq(&task.handle.state, &handle.state))
        {
            task.input = input;
            task.ready = true;
        }
    }
    pub fn cancel_owner(&self, owner: ComponentTypeId) {
        let mut store = self.store.lock();
        if let Some(index) = store
            .attachments
            .iter()
            .position(|(cid, _, _)| *cid == owner)
        {
            store
                .attachments
                .remove(index)
                .1
                .store(false, Ordering::Release);
        }
        store.tasks.retain(|task| task.owner != owner);
    }
}
impl Drop for Behaviors {
    fn drop(&mut self) {
        for (_, token, _) in &self.store.get_mut().attachments {
            token.store(false, Ordering::Release);
        }
    }
}
