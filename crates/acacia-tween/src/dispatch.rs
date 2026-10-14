use crate::TweenId;
use acacia_ecs::World;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TweenCallbackFailure {
    pub playback: TweenId,
    pub message: String,
}

/// Counts user callback attempts and released callback registrations. Bridge
/// transport records and waiter wakeups are not callback invocations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TweenDispatchReport {
    pub invoked: u32,
    pub released: u32,
    pub failures: Vec<TweenCallbackFailure>,
}

pub(crate) type Panic = Box<dyn core::any::Any + Send>;
pub(crate) trait Sink {
    fn invoked(&mut self) {}
    fn released(&mut self, _count: u32) {}
    fn failed(&mut self, playback: TweenId, error: Panic);
}
impl Sink for Vec<Panic> {
    fn failed(&mut self, _: TweenId, error: Panic) {
        self.push(error);
    }
}
impl Sink for TweenDispatchReport {
    fn invoked(&mut self) {
        self.invoked = self.invoked.saturating_add(1);
    }
    fn released(&mut self, count: u32) {
        self.released = self.released.saturating_add(count);
    }
    fn failed(&mut self, playback: TweenId, error: Panic) {
        let message = error
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| error.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "Tween callback panicked with a non-string payload".to_owned());
        self.failures
            .push(TweenCallbackFailure { playback, message });
    }
}

pub(crate) fn invoke(sink: &mut impl Sink, playback: TweenId, callback: impl FnOnce()) {
    sink.invoked();
    if let Err(error) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback)) {
        sink.failed(playback, error);
    }
}

pub fn drain_callbacks(world: &mut World) -> TweenDispatchReport {
    let mut report = TweenDispatchReport::default();
    crate::runtime::dispatch_into(world, &mut report);
    report
}
