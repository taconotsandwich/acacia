//! The execution of one brain, as its holders share it.

use std::sync::Arc;
#[cfg(feature = "native-scripts")]
use std::sync::Weak;

use acacia_core::__private::sync::{Mutex, MutexGuard};

use super::BehaviorInstance;

/// Exclusive use of a [`BehaviorInstance`] until it drops.
pub type BehaviorInstanceGuard<'a> = MutexGuard<'a, BehaviorInstance>;

/// One [`BehaviorInstance`], shared by the entity's `BehaviorRuntimeSet` and
/// the brain that drives it.
///
/// A holder locks it for one operation of the VM and lets go before it
/// answers what the VM yields, so no script code runs under the lock and a
/// leaf may post feedback to its own brain. The engine's native tasks do run
/// under it: they are part of the operation, and reach the world but never a
/// brain.
#[derive(Clone, Debug)]
pub struct BehaviorInstanceHandle(Arc<Mutex<BehaviorInstance>>);

impl BehaviorInstanceHandle {
    pub fn new(instance: BehaviorInstance) -> Self {
        Self(Arc::new(Mutex::new(instance)))
    }

    /// Locks the instance until the guard drops.
    ///
    /// # Panics
    ///
    /// When it is locked already. One world never runs two operations of a
    /// brain at once, so only code inside an operation can ask again, and
    /// waiting would never end.
    pub fn lock(&self) -> BehaviorInstanceGuard<'_> {
        self.0.try_lock().unwrap_or_else(|| {
            panic!(
                "a behavior brain was used while it runs an operation; an engine task cannot reach the brain that \
                 runs it"
            )
        })
    }

    /// The handle without a hold on the instance.
    #[cfg(feature = "native-scripts")]
    pub(crate) fn downgrade(&self) -> WeakInstanceHandle {
        WeakInstanceHandle(Arc::downgrade(&self.0))
    }

    /// Whether both handles share one instance.
    #[cfg(feature = "native-scripts")]
    pub(super) fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// A [`BehaviorInstanceHandle`] that does not keep its instance.
#[cfg(feature = "native-scripts")]
pub(crate) struct WeakInstanceHandle(Weak<Mutex<BehaviorInstance>>);

#[cfg(feature = "native-scripts")]
impl WeakInstanceHandle {
    /// The handle, unless every holder has let go of the instance.
    pub(crate) fn upgrade(&self) -> Option<BehaviorInstanceHandle> {
        self.0.upgrade().map(BehaviorInstanceHandle)
    }
}
