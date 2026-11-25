pub fn register() {
    crate::loaded_asset::register();
    crate::retain_domain_ffi_exports();
}
