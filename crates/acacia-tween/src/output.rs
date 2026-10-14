use crate::{TweenError, TweenTarget, TweenType, TweenValue};
use acacia_ecs::World;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

mod queue;
pub(crate) use queue::*;
#[cfg(feature = "ffi")]
pub(crate) mod registry;

static NEXT_OUTPUT: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub(crate) struct ResolvedOutput {
    pub owner: crate::TweenId,
}

pub(crate) struct OutputState {
    pub id: u64,
    value: Mutex<TweenValue>,
}
impl OutputState {
    pub fn new(value: TweenValue) -> Result<Arc<Self>, TweenError> {
        let value = value.validated().ok_or(TweenError::InvalidValue)?;
        let id = NEXT_OUTPUT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| TweenError::CapacityExceeded)?;
        Ok(Arc::new(Self {
            id,
            value: Mutex::new(value),
        }))
    }
    pub fn read(&self) -> TweenValue {
        *self.value.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn write(&self, value: TweenValue) {
        *self.value.lock().unwrap_or_else(|p| p.into_inner()) = value;
    }
}

pub(crate) type OutputFunction = Arc<dyn Fn(&mut World, TweenValue) + Send + Sync>;
#[derive(Clone)]
pub(crate) enum OutputCallback {
    Native(OutputFunction),
    #[cfg(feature = "ffi")]
    Managed(u64),
}

#[derive(Clone)]
pub(crate) struct OutputTarget {
    pub state: Arc<OutputState>,
    pub callback: OutputCallback,
}
impl std::fmt::Debug for OutputTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Output").field(&self.state.id).finish()
    }
}
impl PartialEq for OutputTarget {
    fn eq(&self, other: &Self) -> bool {
        self.state.id == other.state.id
    }
}
impl Eq for OutputTarget {}

impl<T: TweenType> TweenTarget<T> {
    /// Native-backed value destination. `initial` seeds the retained value;
    /// later plays capture the last sampled value when they activate.
    /// Outputs coalesce to the latest sample until DrainCallbacks and run before
    /// marker/termination handlers. Seeking and preview also queue value writes.
    /// Reset discards undelivered runtime samples and delivers preview restoration.
    pub fn output(
        initial: T,
        callback: impl Fn(&mut World, T) + Send + Sync + 'static,
    ) -> Result<Self, TweenError> {
        let state = OutputState::new(initial.into_value())?;
        Ok(Self::from_output(OutputTarget {
            state,
            callback: OutputCallback::Native(Arc::new(move |world, value| {
                callback(world, T::from_value(value).expect("typed output"));
            })),
        }))
    }
}
