use super::*;

impl<T: Asset> Handle<T> {
    /// Create a new handle in the `NotLoaded` state.
    pub fn new(id: AssetId) -> Handle<T> {
        Handle {
            inner: Arc::new(HandleInner {
                id,
                state: AtomicU8::new(HandleState::NotLoaded as u8),
                data: PayloadSlot::empty(),
                error: Mutex::new(None),
                ref_count: AtomicU32::new(1),
                wakers: Mutex::new(Vec::new()),
                #[cfg(feature = "std")]
                residency: None,
            }),
        }
    }

    #[cfg(feature = "std")]
    pub(crate) fn tracked(id: AssetId, residency: Arc<crate::memory::ResidencyLedger>) -> Self {
        let mut handle = Self::new(id);
        Arc::get_mut(&mut handle.inner)
            .expect("fresh handle is unshared")
            .residency = Some(residency);
        handle
    }

    /// Create an independently reloadable handle sharing an immutable asset version.
    pub fn from_loaded(id: AssetId, data: Arc<T>) -> Self {
        let handle = Self::new(id);
        handle.inner.data.store(Some(data));
        handle
            .inner
            .state
            .store(HandleState::Loaded as u8, Ordering::Release);
        handle
    }
}
