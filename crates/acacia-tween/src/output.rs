use crate::{TweenError, TweenTarget, TweenType, value_ops};
use acacia_ecs::World;
use acacia_value::{Value, ValueShape};
#[cfg(not(feature = "script-bridge"))]
use std::sync::atomic::AtomicU64;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

pub(crate) mod queue;
#[cfg(feature = "script-bridge")]
pub mod registry;

#[cfg(not(feature = "script-bridge"))]
static NEXT_OUTPUT: AtomicU64 = AtomicU64::new(1);

/// The last sampled value. Stored as atomics so writing one each tick takes no
/// lock; only the world thread writes, so readers never see a mixed value.
pub struct OutputState {
    pub id: u64,
    kind: ValueShape,
    components: [AtomicU32; 4],
}
impl OutputState {
    pub fn new(value: Value) -> Result<Arc<Self>, TweenError> {
        let value = value_ops::validated(value).ok_or(TweenError::InvalidValue)?;
        let kind = value.shape();
        let components = value_ops::components(&value).map(|part| AtomicU32::new(part.to_bits()));
        #[cfg(feature = "script-bridge")]
        {
            registry::alloc(kind, components)
        }
        #[cfg(not(feature = "script-bridge"))]
        {
            let id = NEXT_OUTPUT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                .map_err(|_| TweenError::CapacityExceeded)?;
            Ok(Arc::new(Self { id, kind, components }))
        }
    }
    #[inline]
    pub fn read(&self) -> Value {
        value_ops::from_stored(
            self.kind,
            core::array::from_fn(|i| f32::from_bits(self.components[i].load(std::sync::atomic::Ordering::Relaxed))),
        )
    }
    #[inline]
    fn write(&self, components: &[f32; 4]) {
        self.components[0].store(components[0].to_bits(), std::sync::atomic::Ordering::Relaxed);
        self.components[1].store(components[1].to_bits(), std::sync::atomic::Ordering::Relaxed);
        self.components[2].store(components[2].to_bits(), std::sync::atomic::Ordering::Relaxed);
        self.components[3].store(components[3].to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
}

pub(crate) type OutputFunction = Arc<dyn Fn(&mut World, Value) + Send + Sync>;
#[derive(Clone)]
pub(crate) enum OutputCallback {
    Native(OutputFunction),
    #[cfg(feature = "script-bridge")]
    Managed(u64),
}
impl OutputCallback {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Native(a), Self::Native(b)) => Arc::ptr_eq(a, b),
            #[cfg(feature = "script-bridge")]
            (Self::Managed(a), Self::Managed(b)) => a == b,
            #[cfg(feature = "script-bridge")]
            _ => false,
        }
    }
}

#[derive(Clone)]
pub(crate) struct OutputTarget {
    /// The state's id, kept here so a write only has to visit the state to store.
    pub id: u64,
    pub state: Arc<OutputState>,
    pub callback: OutputCallback,
}
impl OutputTarget {
    pub fn new(state: Arc<OutputState>, callback: OutputCallback) -> Self {
        Self {
            id: state.id,
            state,
            callback,
        }
    }
}
impl std::fmt::Debug for OutputTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Output").field(&self.id).finish()
    }
}
impl PartialEq for OutputTarget {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for OutputTarget {}

impl<T: TweenType> TweenTarget<T> {
    /// Native-backed value destination. `initial` seeds the retained value;
    /// later plays capture the last sampled value when they activate.
    /// Outputs coalesce to the latest sample until DrainCallbacks and run before
    /// marker/termination handlers. Seeking and preview also queue value writes.
    /// Reset discards undelivered runtime samples and delivers preview restoration.
    pub(crate) fn output(
        initial: T,
        callback: impl Fn(&mut World, T) + Send + Sync + 'static,
    ) -> Result<Self, TweenError> {
        let state = OutputState::new(initial.into_value())?;
        Ok(Self::from_output(OutputTarget::new(
            state,
            OutputCallback::Native(Arc::new(move |world, value| {
                callback(world, T::from_value(value).expect("typed output"));
            })),
        )))
    }
}
