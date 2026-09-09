use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::future::Future;
use core::pin::Pin;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use core::task::{Context, Poll};

use acacia_core::__private::sync::Mutex;
use acacia_ecs::{Component, ComponentTypeId, World};

use super::containment::guard;
use super::slot::WorldRequestSlot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoroutineFault {
    Panicked,
    PollBudgetExceeded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoroutineStatus {
    Running,
    Completed,
    Cancelled,
    Faulted(CoroutineFault),
}

#[derive(Clone)]
pub struct CoroutineHandle {
    state: Arc<AtomicU8>,
    attachment: Arc<AtomicBool>,
}

impl CoroutineHandle {
    /// Cancellation takes effect before the next poll; dropping a handle detaches it.
    pub fn cancel(&self) {
        let _ = self
            .state
            .compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire);
    }

    pub fn status(&self) -> CoroutineStatus {
        match self.state.load(Ordering::Acquire) {
            1 => CoroutineStatus::Completed,
            3 => CoroutineStatus::Faulted(CoroutineFault::Panicked),
            4 => CoroutineStatus::Faulted(CoroutineFault::PollBudgetExceeded),
            0 if self.attachment.load(Ordering::Acquire) => CoroutineStatus::Running,
            _ => CoroutineStatus::Cancelled,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.status() != CoroutineStatus::Running
    }

    pub(super) fn fault(&self, fault: CoroutineFault) {
        let value = match fault {
            CoroutineFault::Panicked => 3,
            CoroutineFault::PollBudgetExceeded => 4,
        };
        self.state.store(value, Ordering::Release);
    }
}

pub struct CoroutineTask {
    owner: ComponentTypeId,
    sequence: u64,
    handle: CoroutineHandle,
    future: Option<Pin<Box<dyn Future<Output = ()> + Send + 'static>>>,
    slot: WorldRequestSlot,
    pub(super) admission: Option<u64>,
}

impl CoroutineTask {
    pub fn owner(&self) -> ComponentTypeId {
        self.owner
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn handle(&self) -> &CoroutineHandle {
        &self.handle
    }

    pub fn slot(&self) -> &WorldRequestSlot {
        &self.slot
    }

    pub(super) fn fault(&self, fault: CoroutineFault) {
        self.handle.fault(fault);
    }

    pub fn poll(&mut self, context: &mut Context<'_>) -> Poll<()> {
        if self.handle.is_finished() {
            return Poll::Ready(());
        }
        let result = self
            .future
            .as_mut()
            .expect("live task has a future")
            .as_mut()
            .poll(context);
        if result.is_ready() {
            let _ = self
                .handle
                .state
                .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire);
        }
        result
    }
}

impl Drop for CoroutineTask {
    fn drop(&mut self) {
        self.handle.cancel();
        let requests_panicked = self.slot.close();
        let future_panicked = guard(|| drop(self.future.take())).is_err();
        if requests_panicked || future_panicked {
            self.fault(CoroutineFault::Panicked);
        }
    }
}

#[derive(Default)]
struct Store {
    tasks: Vec<CoroutineTask>,
    attachments: Vec<(ComponentTypeId, Arc<AtomicBool>)>,
    next_sequence: u64,
}

/// Entity-owned execution state. Clones intentionally start with an empty store.
#[derive(Default)]
pub struct Coroutines {
    store: Mutex<Store>,
}

impl Component for Coroutines {
    fn name() -> &'static str {
        "acacia_script_rs::Coroutines"
    }
}

impl Clone for Coroutines {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Coroutines {
    pub fn register(world: &mut World) -> ComponentTypeId {
        world.register_clonable_component::<Self>(Self::name())
    }

    pub fn spawn<F: Future<Output = ()> + Send + 'static>(
        &self,
        owner: ComponentTypeId,
        build: impl FnOnce(WorldRequestSlot) -> F,
    ) -> CoroutineHandle {
        let slot = WorldRequestSlot::default();
        let future = Box::pin(build(slot.clone()));
        let mut store = self.store.lock();
        let attachment = match store.attachments.iter().find(|(cid, _)| *cid == owner) {
            Some((_, active)) => active.clone(),
            None => {
                let active = Arc::new(AtomicBool::new(true));
                store.attachments.push((owner, active.clone()));
                active
            }
        };
        let handle = CoroutineHandle {
            state: Arc::new(AtomicU8::new(0)),
            attachment,
        };
        let sequence = store.next_sequence;
        store.next_sequence = sequence
            .checked_add(1)
            .expect("coroutine sequence exhausted");
        store.tasks.push(CoroutineTask {
            owner,
            sequence,
            handle: handle.clone(),
            future: Some(future),
            slot,
            admission: None,
        });
        handle
    }

    pub fn len(&self) -> usize {
        self.store.lock().tasks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Release the store lock before polling user futures or servicing world requests.
    pub fn take_tasks(&self) -> Vec<CoroutineTask> {
        core::mem::take(&mut self.store.lock().tasks)
    }

    pub(super) fn take_runnable_tasks(&self) -> Vec<CoroutineTask> {
        self.store
            .lock()
            .tasks
            .extract_if(.., |task| {
                if task.handle.is_finished() {
                    return true;
                }
                let schedule = &task.slot.schedule;
                if !schedule.active.load(Ordering::Acquire) {
                    return false;
                }
                let ready = schedule.take_ready();
                ready || task.slot.needs_service()
            })
            .collect()
    }

    pub fn restore_tasks(&self, mut tasks: Vec<CoroutineTask>) {
        tasks.retain(|task| !task.handle.is_finished());
        let mut store = self.store.lock();
        store.tasks.append(&mut tasks);
        store.tasks.sort_by_key(CoroutineTask::sequence);
    }

    pub fn cancel_owner(&self, owner: ComponentTypeId) {
        let removed = {
            let mut store = self.store.lock();
            if let Some(index) = store.attachments.iter().position(|(cid, _)| *cid == owner) {
                store
                    .attachments
                    .remove(index)
                    .1
                    .store(false, Ordering::Release);
            }
            let mut retained = Vec::new();
            let mut removed = Vec::new();
            for task in core::mem::take(&mut store.tasks) {
                if task.owner == owner {
                    removed.push(task);
                } else {
                    retained.push(task);
                }
            }
            store.tasks = retained;
            removed
        };
        drop(removed);
    }
}

impl Drop for Coroutines {
    fn drop(&mut self) {
        for (_, active) in &self.store.get_mut().attachments {
            active.store(false, Ordering::Release);
        }
    }
}

#[cfg(test)]
#[path = "../tests/coroutine/store.rs"]
mod tests;
