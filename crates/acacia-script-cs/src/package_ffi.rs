pub(super) fn register() {
    #[cfg(feature = "acacia-persistence")]
    acacia_persistence_ffi::register();
}
