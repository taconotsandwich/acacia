pub fn register() {
    #[cfg(feature = "acacia-input")]
    acacia_input_ffi::register();
    #[cfg(feature = "acacia-persistence")]
    acacia_persistence_ffi::register();
}
