use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::any::{self, Any, TypeId};
use core::fmt;
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use core::task::Waker;

#[cfg(feature = "lockfree-handles")]
use arc_swap::ArcSwapOption;

use acacia_core::__private::sync::Mutex;
use acacia_core::{Asset, AssetId, AssetState};

use crate::error::AssetError;

mod create;

// ---------------------------------------------------------------------------
// HandleInner<T>
// ---------------------------------------------------------------------------

/// The slot a loaded asset's payload lives in, read on every access through a
/// shared reference. Two implementations, one API: `lockfree-handles` selects
/// the `arc_swap` cell, and without it the `RwLock` below -- `parking_lot`
/// under `std`, `spin` on no-`std` -- carries the same three methods with the
/// same signatures, so flipping the feature never reaches a call site.
#[cfg(feature = "lockfree-handles")]
struct PayloadSlot<T>(ArcSwapOption<T>);

#[cfg(feature = "lockfree-handles")]
impl<T> PayloadSlot<T> {
    fn empty() -> Self {
        Self(ArcSwapOption::empty())
    }

    fn load_full(&self) -> Option<Arc<T>> {
        self.0.load_full()
    }

    fn store(&self, value: Option<Arc<T>>) {
        self.0.store(value);
    }
}

#[cfg(not(feature = "lockfree-handles"))]
struct PayloadSlot<T>(acacia_core::__private::sync::RwLock<Option<Arc<T>>>);

#[cfg(not(feature = "lockfree-handles"))]
impl<T> PayloadSlot<T> {
    fn empty() -> Self {
        Self(acacia_core::__private::sync::RwLock::new(None))
    }

    fn load_full(&self) -> Option<Arc<T>> {
        self.0.read().clone()
    }

    fn store(&self, value: Option<Arc<T>>) {
        *self.0.write() = value;
    }
}

struct HandleInner<T: Asset> {
    id: AssetId,
    state: AtomicU8,
    data: PayloadSlot<T>,
    error: Mutex<Option<Arc<AssetError>>>,
    ref_count: AtomicU32,
    wakers: Mutex<Vec<Waker>>,
    #[cfg(feature = "std")]
    residency: Option<Arc<crate::memory::ResidencyLedger>>,
}

// ---------------------------------------------------------------------------
// Handle<T>
// ---------------------------------------------------------------------------

/// A type-safe, ref-counted pointer to an asset.
///
/// `Handle<T>` is cheaply cloneable (Arc internally). The `ref_count` is
/// separate from Arc's reference count: it tracks logical references for
/// the eviction/unloading system. Zero logical refs makes this handle an
/// LRU pool candidate, but does not immediately drop the data.
pub struct Handle<T: Asset> {
    inner: Arc<HandleInner<T>>,
}

impl<T: Asset> Handle<T> {
    /// The asset's unique identifier.
    pub fn id(&self) -> AssetId {
        self.inner.id
    }

    /// Current state of this handle.
    pub fn state(&self) -> AssetState {
        acacia_core::engine::asset_state_from_u8(self.inner.state.load(Ordering::Acquire))
    }

    /// Returns the loaded asset data, or `None` if not yet loaded.
    ///
    /// Returns an `Arc<T>` so the data remains alive even if the handle is
    /// reloaded concurrently. Callers can dereference the `Arc` transparently.
    pub fn get(&self) -> Option<Arc<T>> {
        self.inner.data.load_full()
    }

    /// Returns the error if the load failed, or `None` otherwise.
    pub(crate) fn error(&self) -> Option<Arc<AssetError>> {
        self.inner.error.lock().clone()
    }

    /// The current logical reference count.
    pub(crate) fn ref_count(&self) -> u32 {
        self.inner.ref_count.load(Ordering::Acquire)
    }

    /// Transition from `NotLoaded` to `Loading`.
    /// Returns `true` if the transition succeeded.
    pub(crate) fn set_loading(&self) -> bool {
        self.inner.transition_loading()
    }

    /// Return a failed or missing handle to `NotLoaded` so its catalog load can
    /// be retried without replacing the shared handle identity.
    #[cfg(feature = "std")]
    pub(crate) fn prepare_retry(&self) -> bool {
        let mut error = self.inner.error.lock();
        let state = self.inner.state.load(Ordering::Acquire);
        if state != AssetState::Failed as u8 && state != AssetState::Missing as u8 {
            return false;
        }
        self.inner.data.store(None);
        *error = None;
        self.inner.state.store(AssetState::NotLoaded as u8, Ordering::Release);
        true
    }

    /// Transition from `Loading` to `Loaded` with the given data.
    /// Returns `true` if the transition succeeded.
    pub(crate) fn set_loaded(&self, data: T) -> bool {
        self.set_loaded_with_footprint(data, crate::ResidentFootprint::Unknown)
    }

    pub(crate) fn set_loaded_with_footprint(&self, data: T, footprint: crate::ResidentFootprint) -> bool {
        self.inner.transition_loaded(data, footprint)
    }

    /// Transition from `Loading` to `Failed` with the given error.
    /// Returns `true` if the transition succeeded.
    pub(crate) fn set_failed(&self, error: Arc<AssetError>) -> bool {
        self.inner.transition_failed(error)
    }

    /// Transition from any state to `Missing`.
    ///
    /// Used when an asset's source file is deleted or cannot be found.
    /// When transitioning from `Loaded`, the data is cleared so readers
    /// see `None`. Returns `true` always (unconditional transition).
    pub(crate) fn set_missing(&self) -> bool {
        self.inner.transition_missing();
        true
    }

    /// Hot-reload: atomically swap in new asset data.
    ///
    /// Transitions `Loaded -> Loading -> Loaded`. Returns `true` if the handle
    /// was in the `Loaded` state and the swap succeeded. The caller is
    /// responsible for calling this only from a single reloader thread; the
    /// swap itself is atomic so readers always see either the old or new data.
    pub(crate) fn reload_with(&self, data: T) -> bool {
        self.inner.transition_reload(data, crate::ResidentFootprint::Unknown)
    }

    /// Register a waker to be notified when the handle transitions to
    /// `Loaded` or `Failed`.
    pub(crate) fn add_waker(&self, waker: Waker) {
        let state = self.state();
        if state == AssetState::Loaded || state == AssetState::Failed {
            waker.wake();
            return;
        }
        let mut wakers = self.inner.wakers.lock();
        wakers.push(waker);
    }

    /// Increment the logical reference count.
    pub(crate) fn add_ref(&self) {
        let _ = self
            .inner
            .ref_count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| count.checked_add(1));
    }

    /// Decrement the logical reference count.
    pub(crate) fn remove_ref(&self) {
        decrement_ref_count(&self.inner.ref_count);
    }
}

impl<T: Asset> HandleInner<T> {
    fn transition_loading(&self) -> bool {
        let _error = self.error.lock();
        if self.state.load(Ordering::Acquire) != AssetState::NotLoaded as u8 {
            return false;
        }
        self.state.store(AssetState::Loading as u8, Ordering::Release);
        true
    }

    fn transition_loaded(&self, data: T, footprint: crate::ResidentFootprint) -> bool {
        {
            let mut error = self.error.lock();
            if self.state.load(Ordering::Acquire) != AssetState::Loading as u8 {
                return false;
            }
            *error = None;
            // Publish the payload before storing `Loaded` with `Release` so readers
            // observing `Loaded` via `Acquire` always see `Some(data)`.
            self.publish(data, footprint);
            self.state.store(AssetState::Loaded as u8, Ordering::Release);
        }
        self.wake_all();
        true
    }

    fn transition_failed(&self, new_error: Arc<AssetError>) -> bool {
        {
            let mut error = self.error.lock();
            if self.state.load(Ordering::Acquire) != AssetState::Loading as u8 {
                return false;
            }
            *error = Some(new_error);
            self.state.store(AssetState::Failed as u8, Ordering::Release);
        }
        self.wake_all();
        true
    }

    fn transition_missing(&self) {
        let mut error = self.error.lock();
        self.state.store(AssetState::Missing as u8, Ordering::Release);
        self.data.store(None);
        *error = None;
    }

    fn transition_reload(&self, data: T, footprint: crate::ResidentFootprint) -> bool {
        let mut error = self.error.lock();
        if self.state.load(Ordering::Acquire) != AssetState::Loaded as u8 {
            return false;
        }
        self.state.store(AssetState::Loading as u8, Ordering::Release);
        self.publish(data, footprint);
        *error = None;
        self.state.store(AssetState::Loaded as u8, Ordering::Release);
        true
    }

    fn wake_all(&self) {
        let wakers: Vec<Waker> = self.wakers.lock().drain(..).collect();
        for waker in wakers {
            waker.wake();
        }
    }

    fn publish(&self, data: T, footprint: crate::ResidentFootprint) {
        let data = Arc::new(data);
        #[cfg(feature = "std")]
        if let Some(residency) = &self.residency {
            residency.record(self.id, &data, footprint);
        }
        self.data.store(Some(data));
        #[cfg(not(feature = "std"))]
        let _ = footprint;
    }
}

impl<T: Asset> Clone for Handle<T> {
    fn clone(&self) -> Self {
        let _ = self
            .inner
            .ref_count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| count.checked_add(1));
        Handle {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T: Asset> Drop for Handle<T> {
    fn drop(&mut self) {
        decrement_ref_count(&self.inner.ref_count);
    }
}

fn decrement_ref_count(ref_count: &AtomicU32) {
    let _ = ref_count.try_update(Ordering::AcqRel, Ordering::Acquire, |count| count.checked_sub(1));
}

impl<T: Asset> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handle")
            .field("id", &self.inner.id)
            .field("state", &self.state())
            .field("ref_count", &self.ref_count())
            .finish()
    }
}

// Compile-time Send + Sync assertions
const _: () = {
    fn _assert_send<T: Send>() {}
    fn _assert_sync<T: Sync>() {}
    fn _check<T: Asset>() {
        _assert_send::<Handle<T>>();
        _assert_sync::<Handle<T>>();
    }
};

// ---------------------------------------------------------------------------
// UntypedHandle
// ---------------------------------------------------------------------------

mod erased;
pub use erased::{UntypedHandle, UntypedHandleInner};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/handle/mod.rs"]
mod tests;
