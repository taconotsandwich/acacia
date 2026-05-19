use std::any::Any;
use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Waker;

use arc_swap::ArcSwapOption;

use acacia_core::{Asset, AssetId};

use crate::error::AssetError;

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

struct HandleInner<T: Asset> {
    id: AssetId,
    state: AtomicU8,
    data: ArcSwapOption<T>,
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
    /// Create a new handle in the `NotLoaded` state.
    pub fn new(id: AssetId) -> Handle<T> {
        Handle {
            inner: Arc::new(HandleInner {
                id,
                state: AtomicU8::new(HandleState::NotLoaded as u8),
                data: ArcSwapOption::empty(),
                error: Mutex::new(None),
                ref_count: AtomicU32::new(1),
                wakers: Mutex::new(Vec::new()),
            }),
        }
    }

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
        self.inner
            .error
            .lock()
            .expect("error lock poisoned")
            .clone()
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
            *self.inner.error.lock().expect("error lock poisoned") = None;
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
            *self.inner.error.lock().expect("error lock poisoned") = Some(error);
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
        *self.inner.error.lock().expect("error lock poisoned") = None;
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
        *self.inner.error.lock().expect("error lock poisoned") = None;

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
        let mut wakers = self.inner.wakers.lock().expect("wakers lock poisoned");
        wakers.push(waker);
    }

    /// Increment the logical reference count.
    pub fn add_ref(&self) {
        let _ = self
            .inner
            .ref_count
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count.checked_add(1)
            });
    }

    /// Decrement the logical reference count.
    pub fn remove_ref(&self) {
        decrement_ref_count(&self.inner.ref_count);
    }

    fn wake_all(&self) {
        let mut wakers = self.inner.wakers.lock().expect("wakers lock poisoned");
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
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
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
    let _ = ref_count.fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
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
    fn id(&self) -> AssetId;
    fn state(&self) -> HandleState;
    fn error(&self) -> Option<Arc<AssetError>>;
    fn ref_count(&self) -> u32;
    fn asset_type_id(&self) -> std::any::TypeId;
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
    fn id(&self) -> AssetId {
        self.id
    }

    fn state(&self) -> HandleState {
        HandleState::from_u8(self.state.load(Ordering::Acquire))
    }

    fn error(&self) -> Option<Arc<AssetError>> {
        self.error.lock().expect("error lock poisoned").clone()
    }

    fn ref_count(&self) -> u32 {
        self.ref_count.load(Ordering::Acquire)
    }

    fn asset_type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<T>()
    }

    fn asset_type_name(&self) -> &'static str {
        std::any::type_name::<T>()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn add_ref(&self) {
        let _ = self
            .ref_count
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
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
        *self.error.lock().expect("error lock poisoned") = None;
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
            *self.error.lock().expect("error lock poisoned") = None;
            self.data.store(Some(Arc::new(*typed)));
            let mut wakers = self.wakers.lock().expect("wakers lock poisoned");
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
            *self.error.lock().expect("error lock poisoned") = Some(error);
            let mut wakers = self.wakers.lock().expect("wakers lock poisoned");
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
        *self.error.lock().expect("error lock poisoned") = None;
        let mut wakers = self.wakers.lock().expect("wakers lock poisoned");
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
    pub fn asset_type_id(&self) -> std::any::TypeId {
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
                let _ = typed_arc.ref_count.fetch_update(
                    Ordering::AcqRel,
                    Ordering::Acquire,
                    |count| count.checked_add(1),
                );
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
mod tests {
    use super::*;
    use acacia_core::Resource;

    struct TestAsset {
        value: u32,
    }
    impl Resource for TestAsset {}
    impl Asset for TestAsset {}

    struct OtherAsset;
    impl Resource for OtherAsset {}
    impl Asset for OtherAsset {}

    #[test]
    fn handle_new_is_not_loaded() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        assert_eq!(h.state(), HandleState::NotLoaded);
        assert!(h.get().is_none());
        assert!(h.error().is_none());
    }

    #[test]
    fn handle_state_not_loaded_to_loading() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        assert!(h.set_loading());
        assert_eq!(h.state(), HandleState::Loading);
    }

    #[test]
    fn handle_state_loading_to_loaded() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        assert!(h.set_loaded(TestAsset { value: 42 }));
        assert_eq!(h.state(), HandleState::Loaded);
        assert_eq!(h.get().unwrap().value, 42);
    }

    #[test]
    fn handle_state_loading_to_failed() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        assert!(h.set_failed(Arc::new(AssetError::NotFound("test".into()))));
        assert_eq!(h.state(), HandleState::Failed);
        assert!(h.error().is_some());
        assert!(h.get().is_none());
    }

    #[test]
    fn successful_reload_clears_previous_error() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        assert!(h.set_failed(Arc::new(AssetError::NotFound("old".into()))));
        assert!(h.error().is_some());

        h.inner
            .state
            .store(HandleState::Loading as u8, Ordering::Release);
        assert!(h.set_loaded(TestAsset { value: 7 }));
        assert_eq!(h.state(), HandleState::Loaded);
        assert!(h.error().is_none());
    }

    #[test]
    fn later_failure_replaces_error_detail() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        assert!(h.set_failed(Arc::new(AssetError::NotFound("old".into()))));

        h.inner
            .state
            .store(HandleState::Loading as u8, Ordering::Release);
        assert!(h.set_failed(Arc::new(AssetError::NoLoader("new".into()))));
        assert!(matches!(
            h.error().as_deref(),
            Some(AssetError::NoLoader(message)) if message == "new"
        ));
    }

    #[test]
    fn handle_get_returns_none_when_not_loaded() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        assert!(h.get().is_none());
        h.set_loading();
        assert!(h.get().is_none());
    }

    #[test]
    fn handle_clone_increments_ref_count() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        assert_eq!(h.ref_count(), 1);
        let h2 = h.clone();
        assert_eq!(h.ref_count(), 2);
        assert_eq!(h2.ref_count(), 2);
    }

    #[test]
    fn handle_drop_decrements_ref_count() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        let h2 = h.clone();
        assert_eq!(h.ref_count(), 2);
        drop(h2);
        assert_eq!(h.ref_count(), 1);
    }

    #[test]
    fn handle_clones_share_state() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        let h2 = h.clone();
        h.set_loading();
        assert_eq!(h2.state(), HandleState::Loading);
        h.set_loaded(TestAsset { value: 99 });
        assert_eq!(h2.state(), HandleState::Loaded);
        assert_eq!(h2.get().unwrap().value, 99);
    }

    #[test]
    fn handle_id_preserved() {
        let id = AssetId::new();
        let h = Handle::<TestAsset>::new(id);
        assert_eq!(h.id(), id);
    }

    #[test]
    fn handle_double_set_loaded_fails() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        assert!(h.set_loaded(TestAsset { value: 1 }));
        // Second set_loaded should fail (state already Loaded, CAS from Loading fails)
        assert!(!h.set_loaded(TestAsset { value: 2 }));
        assert_eq!(h.get().unwrap().value, 1);
    }

    #[test]
    fn handle_cannot_skip_to_loaded() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        // Try to go directly from NotLoaded to Loaded -- state CAS should fail
        assert!(!h.set_loaded(TestAsset { value: 1 }));
        assert_eq!(h.state(), HandleState::NotLoaded);
    }

    #[test]
    fn untyped_handle_from_typed() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        let id = h.id();
        let untyped = UntypedHandle::from_typed(&h);
        assert_eq!(untyped.id(), id);
        assert_eq!(untyped.state(), HandleState::NotLoaded);
    }

    #[test]
    fn untyped_handle_typed_round_trip() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        h.set_loaded(TestAsset { value: 77 });

        let untyped = UntypedHandle::from_typed(&h);
        let recovered = untyped.typed::<TestAsset>().expect("downcast should work");
        assert_eq!(recovered.id(), h.id());
        assert_eq!(recovered.state(), HandleState::Loaded);
        assert_eq!(recovered.get().unwrap().value, 77);
    }

    #[test]
    fn untyped_handle_wrong_type_returns_none() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        let untyped = UntypedHandle::from_typed(&h);
        assert!(untyped.typed::<OtherAsset>().is_none());
    }

    #[test]
    fn concurrent_set_loaded_from_multiple_threads() {
        use std::thread;

        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();

        let handles: Vec<_> = (0..10)
            .map(|i| {
                let hc = h.clone();
                thread::spawn(move || hc.set_loaded(TestAsset { value: i }))
            })
            .collect();

        let results: Vec<bool> = handles.into_iter().map(|jh| jh.join().unwrap()).collect();
        let success_count = results.iter().filter(|&&r| r).count();
        assert_eq!(success_count, 1, "exactly one thread should succeed");
        assert_eq!(h.state(), HandleState::Loaded);
    }

    #[test]
    fn handle_add_ref_remove_ref() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        assert_eq!(h.ref_count(), 1);
        h.add_ref();
        assert_eq!(h.ref_count(), 2);
        h.remove_ref();
        assert_eq!(h.ref_count(), 1);
    }

    #[test]
    fn handle_remove_ref_does_not_underflow() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.remove_ref();
        assert_eq!(h.ref_count(), 0);
        h.remove_ref();
        assert_eq!(h.ref_count(), 0);
    }

    #[test]
    fn handle_send_sync_compile_check() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Handle<TestAsset>>();
        assert_send_sync::<UntypedHandle>();
    }

    #[test]
    fn reload_with_swaps_data() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        h.set_loaded(TestAsset { value: 1 });
        assert_eq!(h.state(), HandleState::Loaded);
        assert_eq!(h.get().unwrap().value, 1);

        assert!(h.reload_with(TestAsset { value: 2 }));
        assert_eq!(h.state(), HandleState::Loaded);
        assert_eq!(h.get().unwrap().value, 2);
    }

    #[test]
    fn reload_with_fails_when_not_loaded() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        assert!(!h.reload_with(TestAsset { value: 99 }));
        assert_eq!(h.state(), HandleState::NotLoaded);

        h.set_loading();
        assert!(!h.reload_with(TestAsset { value: 99 }));
        assert_eq!(h.state(), HandleState::Loading);
    }

    #[test]
    fn untyped_erased_set_loaded() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        let untyped = UntypedHandle::from_typed(&h);

        let data: Box<dyn Any + Send + Sync> = Box::new(TestAsset { value: 55 });
        assert!(untyped.erased_set_loaded(data));
        assert_eq!(h.state(), HandleState::Loaded);
        assert_eq!(h.get().unwrap().value, 55);
    }

    #[test]
    fn untyped_erased_set_loaded_wrong_type_fails() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        let untyped = UntypedHandle::from_typed(&h);

        let data: Box<dyn Any + Send + Sync> = Box::new(OtherAsset);
        assert!(!untyped.erased_set_loaded(data));
        assert_eq!(h.state(), HandleState::Loading);
    }

    #[test]
    fn untyped_erased_set_failed() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        let untyped = UntypedHandle::from_typed(&h);

        assert!(untyped.erased_set_failed(Arc::new(AssetError::NotFound("dep failed".into()))));
        assert_eq!(h.state(), HandleState::Failed);
    }

    #[test]
    fn set_missing_from_loaded_clears_data() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        h.set_loaded(TestAsset { value: 42 });
        assert_eq!(h.state(), HandleState::Loaded);
        assert!(h.get().is_some());

        assert!(h.set_missing());
        assert_eq!(h.state(), HandleState::Missing);
        assert!(
            h.get().is_none(),
            "data should be cleared after set_missing"
        );
    }

    #[test]
    fn erased_set_missing_from_loaded() {
        let h = Handle::<TestAsset>::new(AssetId::new());
        h.set_loading();
        h.set_loaded(TestAsset { value: 10 });
        let untyped = UntypedHandle::from_typed(&h);

        untyped.erased_set_missing();
        assert_eq!(h.state(), HandleState::Missing);
        assert!(h.get().is_none());
    }
}
