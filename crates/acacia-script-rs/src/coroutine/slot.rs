use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use core::future::Future;
use core::pin::Pin;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Context, Poll};

use acacia_core::__private::sync::Mutex;

use crate::ScriptCtx;

type WorldOperation = Box<dyn FnOnce(&mut ScriptCtx<'_>) + Send + 'static>;

struct Request {
    operation: WorldOperation,
    live: Arc<AtomicBool>,
}

/// One task's world-request mailbox. Concurrent awaits retain their own typed replies.
#[derive(Clone, Default)]
pub struct WorldRequestSlot {
    pending: Arc<Mutex<VecDeque<Request>>>,
}

impl WorldRequestSlot {
    pub fn request<R: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut ScriptCtx<'_>) -> R + Send + 'static,
    ) -> WorldRequest<R> {
        let reply = Arc::new(Mutex::new(None));
        let output = reply.clone();
        let live = Arc::new(AtomicBool::new(true));
        WorldRequest {
            slot: self.clone(),
            pending: Some(Request {
                operation: Box::new(move |context| {
                    let value = operation(context);
                    *output.lock() = Some(value);
                }),
                live: live.clone(),
            }),
            reply,
            live,
        }
    }

    /// Execute one live request without holding the mailbox or response lock.
    pub fn service(&self, context: &mut ScriptCtx<'_>) -> bool {
        loop {
            let request = self.pending.lock().pop_front();
            let Some(request) = request else {
                return false;
            };
            if request.live.load(Ordering::Acquire) {
                (request.operation)(context);
                return true;
            }
        }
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
            self.slot.pending.lock().push_back(request);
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
