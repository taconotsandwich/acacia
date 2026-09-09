use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use core::future::Future;
use core::pin::Pin;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Context, Poll};

use acacia_core::__private::sync::Mutex;

use crate::ScriptCtx;

use super::containment::guard;
use super::pump::CoroutineTick;
use super::CoroutineContext;

type WorldOperation =
    Box<dyn FnMut(&mut ScriptCtx<'_>, CoroutineTick) -> Poll<()> + Send + 'static>;

pub(super) struct Request {
    operation: WorldOperation,
    live: Arc<AtomicBool>,
    last_attempt: Option<u64>,
    exclusive: bool,
}

impl Request {
    pub fn run(&mut self, context: &mut ScriptCtx<'_>, tick: CoroutineTick) -> Poll<()> {
        if self.live.load(Ordering::Acquire) {
            (self.operation)(context, tick)
        } else {
            Poll::Ready(())
        }
    }
}

pub(super) enum RequestService {
    Idle,
    Serviced,
    Deferred(Request),
}

#[derive(Default)]
struct Mailbox {
    pending: VecDeque<Request>,
    tick: CoroutineTick,
    closed: bool,
}

/// One task's world-request mailbox. Concurrent awaits retain their own typed replies.
#[derive(Clone, Default)]
pub struct WorldRequestSlot {
    mailbox: Arc<Mutex<Mailbox>>,
    pub(super) schedule: Arc<super::wait_state::TaskSchedule>,
}

impl WorldRequestSlot {
    pub fn request<R: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut ScriptCtx<'_>) -> R + Send + 'static,
    ) -> WorldRequest<R> {
        self.make_request(operation, false)
    }

    pub(super) fn exclusive_request<R: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut ScriptCtx<'_>) -> R + Send + 'static,
    ) -> WorldRequest<R> {
        self.make_request(operation, true)
    }

    fn make_request<R: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut ScriptCtx<'_>) -> R + Send + 'static,
        exclusive: bool,
    ) -> WorldRequest<R> {
        let mut operation = Some(operation);
        self.build_request(
            move |context, _| {
                Poll::Ready(operation.take().expect("world operation already completed")(context))
            },
            exclusive,
        )
    }

    pub fn context(&self, entity: acacia_ecs::Entity) -> CoroutineContext {
        CoroutineContext {
            entity,
            slot: self.clone(),
        }
    }

    pub(crate) fn set_tick(&self, tick: CoroutineTick) {
        self.mailbox.lock().tick = tick;
        self.schedule.set_tick(tick);
    }

    pub(super) fn needs_service(&self) -> bool {
        !self.mailbox.lock().pending.is_empty()
    }

    pub(super) fn close(&self) -> bool {
        let requests = {
            let mut mailbox = self.mailbox.lock();
            mailbox.closed = true;
            core::mem::take(&mut mailbox.pending)
        };
        let mut panicked = false;
        for request in requests {
            panicked |= guard(|| drop(request)).is_err();
        }
        panicked
    }

    pub(crate) fn poll_request<R: Send + 'static>(
        &self,
        operation: impl FnMut(&mut ScriptCtx<'_>, CoroutineTick) -> Poll<R> + Send + 'static,
    ) -> WorldRequest<R> {
        self.build_request(operation, false)
    }

    fn build_request<R: Send + 'static>(
        &self,
        mut operation: impl FnMut(&mut ScriptCtx<'_>, CoroutineTick) -> Poll<R> + Send + 'static,
        exclusive: bool,
    ) -> WorldRequest<R> {
        let reply = Arc::new(Mutex::new(None));
        let output = reply.clone();
        let schedule = self.schedule.clone();
        let live = Arc::new(AtomicBool::new(true));
        WorldRequest {
            slot: self.clone(),
            pending: Some(Request {
                operation: Box::new(move |context, tick| {
                    operation(context, tick).map(|value| {
                        *output.lock() = Some(value);
                        schedule.notify();
                    })
                }),
                live: live.clone(),
                last_attempt: None,
                exclusive,
            }),
            reply,
            live,
        }
    }

    /// Execute one live request without holding the mailbox or response lock.
    pub fn service(&self, context: &mut ScriptCtx<'_>) -> bool {
        matches!(self.service_next(context, false), RequestService::Serviced)
    }

    pub(super) fn service_next(
        &self,
        context: &mut ScriptCtx<'_>,
        declared: bool,
    ) -> RequestService {
        let count = self.mailbox.lock().pending.len();
        for _ in 0..count {
            let (request, tick) = {
                let mut mailbox = self.mailbox.lock();
                (mailbox.pending.pop_front(), mailbox.tick)
            };
            let Some(mut request) = request else { break };
            if !request.live.load(Ordering::Acquire) {
                continue;
            }
            if request.last_attempt != Some(tick.ordinal) {
                if declared && request.exclusive {
                    return RequestService::Deferred(request);
                }
                if request.run(context, tick).is_pending() {
                    request.last_attempt = Some(tick.ordinal);
                    self.mailbox.lock().pending.push_back(request);
                }
                // Even a parked predicate may enqueue commands. Finish this
                // scope before servicing another request with a fresh context.
                return RequestService::Serviced;
            }
            self.mailbox.lock().pending.push_back(request);
        }
        RequestService::Idle
    }
}

pub struct WorldRequest<R> {
    slot: WorldRequestSlot,
    pending: Option<Request>,
    reply: Arc<Mutex<Option<R>>>,
    live: Arc<AtomicBool>,
}

impl<R> Future for WorldRequest<R> {
    type Output = R;

    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<R> {
        if let Some(value) = self.reply.lock().take() {
            return Poll::Ready(value);
        }
        if let Some(request) = self.pending.take() {
            let rejected = {
                let mut mailbox = self.slot.mailbox.lock();
                if mailbox.closed {
                    Some(request)
                } else {
                    mailbox.pending.push_back(request);
                    None
                }
            };
            drop(rejected);
        }
        Poll::Pending
    }
}

impl<R> Drop for WorldRequest<R> {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
    }
}

#[cfg(test)]
#[path = "../tests/coroutine/slot.rs"]
mod tests;
