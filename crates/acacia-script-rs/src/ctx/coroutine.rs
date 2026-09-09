use core::future::Future;

use crate::coroutine::{CoroutineContext, CoroutineHandle, Coroutines};

use super::ScriptCtx;

impl ScriptCtx<'_> {
    /// Spawn an entity-owned task. The builder receives an owned context; the
    /// future cannot retain this callback's world borrow or script reference.
    pub fn spawn_coroutine<F: Future<Output = ()> + Send + 'static>(
        &mut self,
        build: impl FnOnce(CoroutineContext) -> F,
    ) -> CoroutineHandle {
        let owner = self
            .self_cid
            .or(self.coroutine_owner)
            .expect("spawn_coroutine requires a script callback or coroutine context");
        let entity = self.entity;
        self.get::<Coroutines>()
            .expect("script attachment must carry its coroutine store")
            .spawn(owner, |slot| build(slot.context(entity)))
    }
}
