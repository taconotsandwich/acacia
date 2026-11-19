use super::*;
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
    fn erased_reload_with(
        &self,
        data: Box<dyn Any + Send + Sync>,
        footprint: crate::ResidentFootprint,
    ) -> bool;

    /// Type-erased set_loaded. Transitions Loading -> Loaded with erased data.
    /// `data` must be a `Box<T>` for the correct asset type.
    fn erased_set_loaded(
        &self,
        data: Box<dyn Any + Send + Sync>,
        footprint: crate::ResidentFootprint,
    ) -> bool;

    /// Type-erased set_failed. Transitions Loading -> Failed.
    fn erased_set_failed(&self, error: Arc<crate::error::AssetError>) -> bool;

    /// Type-erased set_missing. Transitions any state to Missing.
    fn erased_set_missing(&self);
    fn allocation_state(&self) -> Option<(usize, bool)>;
}

impl<T: Asset> UntypedHandleInner for HandleInner<T> {
    fn with_loaded(&self, visit: &mut dyn FnMut(&dyn Any)) -> bool {
        let Some(data) = self.data.load_full() else {
            return false;
        };
        visit(data.as_ref());
        true
    }

    fn allocation_state(&self) -> Option<(usize, bool)> {
        let data = self.data.load_full()?;
        Some((Arc::as_ptr(&data) as usize, Arc::strong_count(&data) > 2))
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

    fn erased_reload_with(
        &self,
        data: Box<dyn Any + Send + Sync>,
        footprint: crate::ResidentFootprint,
    ) -> bool {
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
        self.publish(*typed, footprint);
        *self.error.lock() = None;
        self.state
            .store(HandleState::Loaded as u8, Ordering::Release);
        true
    }

    fn erased_set_loaded(
        &self,
        data: Box<dyn Any + Send + Sync>,
        footprint: crate::ResidentFootprint,
    ) -> bool {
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
            self.publish(*typed, footprint);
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
    #[cfg(feature = "std")]
    pub(crate) fn allocation_state(&self) -> Option<(usize, bool)> {
        self.inner.allocation_state()
    }

    #[cfg(feature = "std")]
    pub(crate) fn erased_reload_with_footprint(
        &self,
        data: Box<dyn Any + Send + Sync>,
        footprint: crate::ResidentFootprint,
    ) -> bool {
        self.inner.erased_reload_with(data, footprint)
    }

    #[cfg(feature = "std")]
    pub(crate) fn erased_set_loaded_with_footprint(
        &self,
        data: Box<dyn Any + Send + Sync>,
        footprint: crate::ResidentFootprint,
    ) -> bool {
        self.inner.erased_set_loaded(data, footprint)
    }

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
        self.inner
            .erased_reload_with(data, crate::ResidentFootprint::Unknown)
    }

    /// Type-erased set_loaded. See `UntypedHandleInner::erased_set_loaded`.
    pub fn erased_set_loaded(&self, data: Box<dyn Any + Send + Sync>) -> bool {
        self.inner
            .erased_set_loaded(data, crate::ResidentFootprint::Unknown)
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
