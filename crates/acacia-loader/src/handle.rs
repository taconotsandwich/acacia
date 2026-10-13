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
use acacia_core::{Asset, AssetId};

use crate::error::AssetError;

mod create;

// ---------------------------------------------------------------------------
// HandleState
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum HandleState {
    NotLoaded = 0,
    Loading = 1,
    Loaded = 2,
    Failed = 3,
    Missing = 4,
}

impl HandleState {
    fn from_u8(v: u8) -> HandleState {
        match v {
            0 => HandleState::NotLoaded,
            1 => HandleState::Loading,
            2 => HandleState::Loaded,
            3 => HandleState::Failed,
            4 => HandleState::Missing,
            _ => HandleState::NotLoaded,
        }
    }
}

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
    pub fn state(&self) -> HandleState {
        HandleState::from_u8(self.inner.state.load(Ordering::Acquire))
    }

    /// Returns the loaded asset data, or `None` if not yet loaded.
    ///
    /// Returns an `Arc<T>` so the data remains alive even if the handle is
    /// reloaded concurrently. Callers can dereference the `Arc` transparently.
    pub fn get(&self) -> Option<Arc<T>> {
        self.inner.data.load_full()
    }

    /// Returns the error if the load failed, or `None` otherwise.
    pub fn error(&self) -> Option<Arc<AssetError>> {
        self.inner.error.lock().clone()
    }

    /// The current logical reference count.
    pub fn ref_count(&self) -> u32 {
        self.inner.ref_count.load(Ordering::Acquire)
    }

    /// Transition from `NotLoaded` to `Loading`.
    /// Returns `true` if the transition succeeded.
    pub fn set_loading(&self) -> bool {
        self.inner
            .state
            .compare_exchange(
                HandleState::NotLoaded as u8,
                HandleState::Loading as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    /// Return a failed or missing handle to `NotLoaded` so its catalog load can
    /// be retried without replacing the shared handle identity.
    #[cfg(feature = "std")]
    pub(crate) fn prepare_retry(&self) -> bool {
        loop {
            let state = self.inner.state.load(Ordering::Acquire);
            if state != HandleState::Failed as u8 && state != HandleState::Missing as u8 {
                return false;
            }
            if self
                .inner
                .state
                .compare_exchange(
                    state,
                    HandleState::NotLoaded as u8,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
            {
                self.inner.data.store(None);
                *self.inner.error.lock() = None;
                return true;
            }
        }
    }

    /// Transition from `Loading` to `Loaded` with the given data.
    /// Returns `true` if the transition succeeded.
    pub fn set_loaded(&self, data: T) -> bool {
        let ok = self
            .inner
            .state
            .compare_exchange(
                HandleState::Loading as u8,
                HandleState::Loaded as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok();
        if ok {
            *self.inner.error.lock() = None;
            self.inner.data.store(Some(Arc::new(data)));
            self.wake_all();
        }
        ok
    }

    /// Transition from `Loading` to `Failed` with the given error.
    /// Returns `true` if the transition succeeded.
    pub fn set_failed(&self, error: Arc<AssetError>) -> bool {
        let ok = self
            .inner
            .state
            .compare_exchange(
                HandleState::Loading as u8,
                HandleState::Failed as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok();
        if ok {
            *self.inner.error.lock() = Some(error);
            self.wake_all();
        }
        ok
    }

    /// Transition from any state to `Missing`.
    ///
    /// Used when an asset's source file is deleted or cannot be found.
    /// When transitioning from `Loaded`, the data is cleared so readers
    /// see `None`. Returns `true` always (unconditional transition).
    pub fn set_missing(&self) -> bool {
        self.inner
            .state
            .store(HandleState::Missing as u8, Ordering::Release);
        // Clear data so readers see None.
        self.inner.data.store(None);
        *self.inner.error.lock() = None;
        true
    }

    /// Hot-reload: atomically swap in new asset data.
    ///
    /// Transitions `Loaded -> Loading -> Loaded`. Returns `true` if the handle
    /// was in the `Loaded` state and the swap succeeded. The caller is
    /// responsible for calling this only from a single reloader thread; the
    /// swap itself is atomic so readers always see either the old or new data.
    pub fn reload_with(&self, data: T) -> bool {
        // Step 1: Loaded -> Loading (mark in-progress).
        let entered_loading = self
            .inner
            .state
            .compare_exchange(
                HandleState::Loaded as u8,
                HandleState::Loading as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok();
        if !entered_loading {
            return false;
        }

        // Step 2: Swap data atomically so concurrent readers are never blocked.
        self.inner.data.store(Some(Arc::new(data)));
        *self.inner.error.lock() = None;

        // Step 3: Loading -> Loaded.
        self.inner
            .state
            .store(HandleState::Loaded as u8, Ordering::Release);

        true
    }

    /// Register a waker to be notified when the handle transitions to
    /// `Loaded` or `Failed`.
    pub fn add_waker(&self, waker: Waker) {
        let state = self.state();
        if state == HandleState::Loaded || state == HandleState::Failed {
            waker.wake();
            return;
        }
        let mut wakers = self.inner.wakers.lock();
        wakers.push(waker);
    }

    /// Increment the logical reference count.
    pub fn add_ref(&self) {
        let _ = self
            .inner
            .ref_count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count.checked_add(1)
            });
    }

    /// Decrement the logical reference count.
    pub fn remove_ref(&self) {
        decrement_ref_count(&self.inner.ref_count);
    }

    fn wake_all(&self) {
        let mut wakers = self.inner.wakers.lock();
        for waker in wakers.drain(..) {
            waker.wake();
        }
    }
}

impl<T: Asset> Clone for Handle<T> {
    fn clone(&self) -> Self {
        let _ = self
            .inner
            .ref_count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count.checked_add(1)
            });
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
    let _ = ref_count.try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
        count.checked_sub(1)
    });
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

/// Type-erased interface for handles that can be downcast back to `Handle<T>`.
pub trait UntypedHandleInner: Send + Sync {
    fn with_loaded(&self, visit: &mut dyn FnMut(&dyn Any)) -> bool;
    fn id(&self) -> AssetId;
    fn state(&self) -> HandleState;
    fn error(&self) -> Option<Arc<AssetError>>;
    fn ref_count(&self) -> u32;
    fn asset_type_id(&self) -> TypeId;
    fn asset_type_name(&self) -> &'static str;
    fn as_any(&self) -> &dyn Any;
    fn add_ref(&self);
    fn remove_ref(&self);
    /// Type-erased hot-reload. `data` must be a `Box<T>` for the correct asset type.
    /// Returns `true` if the reload succeeded.
    fn erased_reload_with(&self, data: Box<dyn Any + Send + Sync>) -> bool;

    /// Type-erased set_loaded. Transitions Loading -> Loaded with erased data.
    /// `data` must be a `Box<T>` for the correct asset type.
    fn erased_set_loaded(&self, data: Box<dyn Any + Send + Sync>) -> bool;

    /// Type-erased set_failed. Transitions Loading -> Failed.
    fn erased_set_failed(&self, error: Arc<crate::error::AssetError>) -> bool;

    /// Type-erased set_missing. Transitions any state to Missing.
    fn erased_set_missing(&self);
}

impl<T: Asset> UntypedHandleInner for HandleInner<T> {
    fn with_loaded(&self, visit: &mut dyn FnMut(&dyn Any)) -> bool {
        let Some(data) = self.data.load_full() else {
            return false;
        };
        visit(data.as_ref());
        true
    }
    fn id(&self) -> AssetId {
        self.id
    }

    fn state(&self) -> HandleState {
        HandleState::from_u8(self.state.load(Ordering::Acquire))
    }

    fn error(&self) -> Option<Arc<AssetError>> {
        self.error.lock().clone()
    }

    fn ref_count(&self) -> u32 {
        self.ref_count.load(Ordering::Acquire)
    }

    fn asset_type_id(&self) -> TypeId {
        TypeId::of::<T>()
    }

    fn asset_type_name(&self) -> &'static str {
        any::type_name::<T>()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn add_ref(&self) {
        let _ = self
            .ref_count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count.checked_add(1)
            });
    }

    fn remove_ref(&self) {
        decrement_ref_count(&self.ref_count);
    }

    fn erased_reload_with(&self, data: Box<dyn Any + Send + Sync>) -> bool {
        let Ok(typed) = data.downcast::<T>() else {
            return false;
        };
        // Replicate reload_with logic on HandleInner directly.
        let entered_loading = self
            .state
            .compare_exchange(
                HandleState::Loaded as u8,
                HandleState::Loading as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok();
        if !entered_loading {
            return false;
        }
        self.data.store(Some(Arc::new(*typed)));
        *self.error.lock() = None;
        self.state
            .store(HandleState::Loaded as u8, Ordering::Release);
        true
    }

    fn erased_set_loaded(&self, data: Box<dyn Any + Send + Sync>) -> bool {
        let Ok(typed) = data.downcast::<T>() else {
            return false;
        };
        let ok = self
            .state
            .compare_exchange(
                HandleState::Loading as u8,
                HandleState::Loaded as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok();
        if ok {
            *self.error.lock() = None;
            self.data.store(Some(Arc::new(*typed)));
            let mut wakers = self.wakers.lock();
            for waker in wakers.drain(..) {
                waker.wake();
            }
        }
        ok
    }

    fn erased_set_failed(&self, error: Arc<crate::error::AssetError>) -> bool {
        let ok = self
            .state
            .compare_exchange(
                HandleState::Loading as u8,
                HandleState::Failed as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok();
        if ok {
            *self.error.lock() = Some(error);
            let mut wakers = self.wakers.lock();
            for waker in wakers.drain(..) {
                waker.wake();
            }
        }
        ok
    }

    fn erased_set_missing(&self) {
        self.state
            .store(HandleState::Missing as u8, Ordering::Release);
        // Clear data so readers see None.
        self.data.store(None);
        *self.error.lock() = None;
        let mut wakers = self.wakers.lock();
        for waker in wakers.drain(..) {
            waker.wake();
        }
    }
}

/// A type-erased handle that can be downcast to `Handle<T>`.
pub struct UntypedHandle {
    inner: Arc<dyn UntypedHandleInner>,
    erased: Arc<dyn Any + Send + Sync>,
}

impl UntypedHandle {
    /// Borrow the resident payload for one synchronous visit, if it is loaded.
    pub fn with_loaded(&self, visit: &mut dyn FnMut(&dyn Any)) -> bool {
        self.inner.with_loaded(visit)
    }
    /// Create an `UntypedHandle` from a typed `Handle<T>`.
    pub fn from_typed<T: Asset>(handle: &Handle<T>) -> UntypedHandle {
        UntypedHandle {
            inner: Arc::clone(&handle.inner) as Arc<dyn UntypedHandleInner>,
            erased: Arc::clone(&handle.inner) as Arc<dyn Any + Send + Sync>,
        }
    }

    /// The asset's unique identifier.
    pub fn id(&self) -> AssetId {
        self.inner.id()
    }

    /// Current state of this handle.
    pub fn state(&self) -> HandleState {
        self.inner.state()
    }

    /// Returns the error if the load failed, or `None` otherwise.
    pub fn error(&self) -> Option<Arc<AssetError>> {
        self.inner.error()
    }

    /// The current logical reference count.
    pub fn ref_count(&self) -> u32 {
        self.inner.ref_count()
    }

    /// Increment the underlying logical asset reference count.
    pub fn add_ref(&self) {
        self.inner.add_ref();
    }

    /// Decrement the underlying logical asset reference count.
    pub fn remove_ref(&self) {
        self.inner.remove_ref();
    }

    /// Runtime `TypeId` of the typed asset stored by this handle.
    pub fn asset_type_id(&self) -> TypeId {
        self.inner.asset_type_id()
    }

    /// Rust type name of the typed asset stored by this handle.
    pub fn asset_type_name(&self) -> &'static str {
        self.inner.asset_type_name()
    }

    /// Type-erased hot-reload. `data` must be a `Box<T>` for the correct asset type.
    /// Returns `true` if the reload succeeded.
    pub fn erased_reload_with(&self, data: Box<dyn Any + Send + Sync>) -> bool {
        self.inner.erased_reload_with(data)
    }

    /// Type-erased set_loaded. See `UntypedHandleInner::erased_set_loaded`.
    pub fn erased_set_loaded(&self, data: Box<dyn Any + Send + Sync>) -> bool {
        self.inner.erased_set_loaded(data)
    }

    /// Type-erased set_failed. See `UntypedHandleInner::erased_set_failed`.
    pub fn erased_set_failed(&self, error: Arc<crate::error::AssetError>) -> bool {
        self.inner.erased_set_failed(error)
    }

    /// Type-erased set_missing. Transitions any state to `Missing` and clears data.
    pub fn erased_set_missing(&self) {
        self.inner.erased_set_missing();
    }

    /// Attempt to downcast back to a typed `Handle<T>`.
    /// Returns `None` if the underlying asset type does not match `T`.
    pub fn typed<T: Asset>(&self) -> Option<Handle<T>> {
        let erased = Arc::clone(&self.erased);
        match erased.downcast::<HandleInner<T>>() {
            Ok(typed_arc) => {
                let _ =
                    typed_arc
                        .ref_count
                        .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                            count.checked_add(1)
                        });
                Some(Handle { inner: typed_arc })
            }
            Err(_) => None,
        }
    }
}

impl Clone for UntypedHandle {
    fn clone(&self) -> Self {
        UntypedHandle {
            inner: Arc::clone(&self.inner),
            erased: Arc::clone(&self.erased),
        }
    }
}

impl fmt::Debug for UntypedHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UntypedHandle")
            .field("id", &self.inner.id())
            .field("state", &self.inner.state())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/handle/mod.rs"]
mod tests;
