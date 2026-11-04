use crate::{TweenError, TweenTarget, TweenType, TweenValue, value::TweenValueKind};
use acacia_ecs::World;
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicU64, Ordering},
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

/// The last sampled value. Stored as atomics so writing one each tick takes no
/// lock; only the world thread writes, so readers never see a mixed value.
pub(crate) struct OutputState {
    pub id: u64,
    kind: TweenValueKind,
    components: [AtomicU32; 4],
    /// Where a queue last placed this output. Queues check it against their own
    /// slot, because an output can be shared between worlds.
    slot: AtomicU32,
}
impl OutputState {
    pub fn new(value: TweenValue) -> Result<Arc<Self>, TweenError> {
        let value = value.validated().ok_or(TweenError::InvalidValue)?;
        let id = NEXT_OUTPUT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| TweenError::CapacityExceeded)?;
        Ok(Arc::new(Self {
            id,
            kind: value.kind(),
            components: value
                .components()
                .map(|part| AtomicU32::new(part.to_bits())),
            slot: AtomicU32::new(u32::MAX),
        }))
    }
    #[inline]
    pub fn kind(&self) -> TweenValueKind {
        self.kind
    }
    #[inline]
    pub fn read(&self) -> TweenValue {
        TweenValue::from_stored(
            self.kind,
            core::array::from_fn(|i| f32::from_bits(self.components[i].load(Ordering::Relaxed))),
        )
    }
    #[inline]
    fn write(&self, value: TweenValue) {
        for (slot, part) in self.components.iter().zip(value.components()) {
            slot.store(part.to_bits(), Ordering::Relaxed);
        }
    }
}

pub(crate) type OutputFunction = Arc<dyn Fn(&mut World, TweenValue) + Send + Sync>;
#[derive(Clone)]
pub(crate) enum OutputCallback {
    Native(OutputFunction),
    #[cfg(feature = "ffi")]
    Managed(u64),
}
impl OutputCallback {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Native(a), Self::Native(b)) => Arc::ptr_eq(a, b),
            #[cfg(feature = "ffi")]
            (Self::Managed(a), Self::Managed(b)) => a == b,
            #[cfg(feature = "ffi")]
            _ => false,
        }
    }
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
