use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use core::future::Future;
use core::pin::Pin;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Context, Poll};

use acacia_core::__private::sync::Mutex;

use crate::ScriptCtx;

use super::pump::CoroutineTick;
use super::CoroutineContext;

type WorldOperation =
    Box<dyn FnMut(&mut ScriptCtx<'_>, CoroutineTick) -> Poll<()> + Send + 'static>;

struct Request {
    operation: WorldOperation,
    live: Arc<AtomicBool>,
    last_attempt: Option<u64>,
}

#[derive(Default)]
struct Mailbox {
    pending: VecDeque<Request>,
    tick: CoroutineTick,
}

/// One task's world-request mailbox. Concurrent awaits retain their own typed replies.
#[derive(Clone, Default)]
pub struct WorldRequestSlot {
    mailbox: Arc<Mutex<Mailbox>>,
}

impl WorldRequestSlot {
    pub fn request<R: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut ScriptCtx<'_>) -> R + Send + 'static,
    ) -> WorldRequest<R> {
        let mut operation = Some(operation);
        self.poll_request(move |context, _| {
            Poll::Ready(operation.take().expect("world operation already completed")(context))
        })
    }

    pub fn context(&self, entity: acacia_ecs::Entity) -> CoroutineContext {
        CoroutineContext {
            entity,
            slot: self.clone(),
        }
    }

    pub(crate) fn set_tick(&self, tick: CoroutineTick) {
        self.mailbox.lock().tick = tick;
    }

    pub(crate) fn poll_request<R: Send + 'static>(
        &self,
        mut operation: impl FnMut(&mut ScriptCtx<'_>, CoroutineTick) -> Poll<R> + Send + 'static,
    ) -> WorldRequest<R> {
        let reply = Arc::new(Mutex::new(None));
        let output = reply.clone();
        let live = Arc::new(AtomicBool::new(true));
        WorldRequest {
            slot: self.clone(),
            pending: Some(Request {
                operation: Box::new(move |context, tick| {
                    operation(context, tick).map(|value| {
                        *output.lock() = Some(value);
                    })
                }),
                live: live.clone(),
                last_attempt: None,
            }),
            reply,
            live,
        }
    }

    /// Execute one live request without holding the mailbox or response lock.
    pub fn service(&self, context: &mut ScriptCtx<'_>) -> bool {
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
                if (request.operation)(context, tick).is_ready() {
                    return true;
                }
                request.last_attempt = Some(tick.ordinal);
            }
            self.mailbox.lock().pending.push_back(request);
        }
        false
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
            self.slot.mailbox.lock().pending.push_back(request);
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
