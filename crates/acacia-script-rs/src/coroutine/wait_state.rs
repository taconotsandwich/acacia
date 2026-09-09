use alloc::sync::Arc;
use alloc::task::Wake;
use alloc::vec::Vec;
use core::future::Future;
use core::pin::Pin;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Context, Poll, Waker};

use acacia_core::__private::sync::Mutex;

use super::pump::{CoroutinePhase, CoroutineTick};
use super::store::CoroutineHandle;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WaitCondition {
    Seconds(f64),
    Phase(CoroutinePhase),
}

#[derive(Clone, Copy, Debug)]
pub struct WaitSnapshot {
    pub condition: WaitCondition,
    pub ready: bool,
}

struct WaitRecord {
    condition: WaitCondition,
    started: CoroutineTick,
    last_frame: u64,
    ready: bool,
    waker: Option<Waker>,
}

#[derive(Default)]
struct Waits {
    tick: CoroutineTick,
    records: Vec<Option<WaitRecord>>,
}

/// Shared by an ECS scheduling row and its future. No closure, result mailbox,
/// or separate allocation is needed for each built-in wait.
pub(super) struct TaskSchedule {
    waits: Mutex<Waits>,
    ready: AtomicBool,
    pub active: AtomicBool,
}

impl Default for TaskSchedule {
    fn default() -> Self {
        Self {
            waits: Mutex::new(Waits::default()),
            ready: AtomicBool::new(true),
            active: AtomicBool::new(true),
        }
    }
}

impl Wake for TaskSchedule {
    fn wake(self: Arc<Self>) {
        self.notify();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.notify();
    }
}

impl TaskSchedule {
    pub fn notify(&self) {
        self.ready.store(true, Ordering::Release);
    }
    pub fn take_ready(&self) -> bool {
        self.ready.swap(false, Ordering::AcqRel)
    }
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }
    pub fn set_tick(&self, tick: CoroutineTick) {
        self.waits.lock().tick = tick;
    }

    pub fn snapshots(&self) -> Vec<WaitSnapshot> {
        self.waits
            .lock()
            .records
            .iter()
            .flatten()
            .map(|record| WaitSnapshot {
                condition: record.condition,
                ready: record.ready,
            })
            .collect()
    }

    /// Called by the ECS preparation pass, independently of future polling.
    pub fn advance(
        &self,
        tick: CoroutineTick,
        delta: f32,
        active: bool,
        handle: &CoroutineHandle,
        wakes: &mut Vec<(CoroutineHandle, Waker)>,
    ) -> bool {
        self.active.store(active, Ordering::Release);
        let mut waits = self.waits.lock();
        waits.tick = tick;
        if !active {
            return true;
        }
        for record in waits.records.iter_mut().flatten() {
            if record.ready {
                continue;
            }
            record.ready = match &mut record.condition {
                WaitCondition::Seconds(remaining) => {
                    if tick.phase != CoroutinePhase::Update || tick.frame == record.last_frame {
                        continue;
                    }
                    if !delta.is_finite() || delta < 0.0 {
                        return false;
                    }
                    record.last_frame = tick.frame;
                    *remaining -= f64::from(delta);
                    *remaining <= 0.0
                }
                WaitCondition::Phase(phase) => {
                    tick.phase == *phase
                        && if *phase == CoroutinePhase::Update {
                            tick.frame > record.started.frame
                        } else {
                            tick.ordinal > record.started.ordinal
                        }
                }
            };
            if record.ready {
                self.notify();
                if let Some(waker) = record.waker.take() {
                    wakes.push((handle.clone(), waker));
                }
            }
        }
        true
    }

    fn insert(&self, condition: WaitCondition, waker: Waker) -> usize {
        let mut waits = self.waits.lock();
        let tick = waits.tick;
        let record = Some(WaitRecord {
            condition,
            started: tick,
            last_frame: tick.frame,
            ready: false,
            waker: Some(waker),
        });
        if let Some(index) = waits.records.iter().position(Option::is_none) {
            waits.records[index] = record;
            index
        } else {
            waits.records.push(record);
            waits.records.len() - 1
        }
    }
}

pub struct WaitRequest {
    schedule: Arc<TaskSchedule>,
    condition: WaitCondition,
    index: Option<usize>,
}

impl WaitRequest {
    pub(super) fn new(schedule: Arc<TaskSchedule>, condition: WaitCondition) -> Self {
        Self {
            schedule,
            condition,
            index: None,
        }
    }
}

impl Future for WaitRequest {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let Some(index) = self.index else {
            self.index = Some(self.schedule.insert(self.condition, cx.waker().clone()));
            return Poll::Pending;
        };
        let waker = cx.waker().clone();
        let (ready, removed, old_waker) = {
            let mut waits = self.schedule.waits.lock();
            if waits.records[index].as_ref().expect("live wait").ready {
                (true, waits.records[index].take(), None)
            } else {
                (
                    false,
                    None,
                    waits.records[index].as_mut().unwrap().waker.replace(waker),
                )
            }
        };
        drop((removed, old_waker));
        if ready {
            self.index = None;
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

impl Drop for WaitRequest {
    fn drop(&mut self) {
        if let Some(index) = self.index.take() {
            let removed = self.schedule.waits.lock().records[index].take();
            drop(removed);
        }
    }
}
