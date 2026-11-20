mod acacia_ffi_abi {}

crate::export_editor_plugin!();

#[test]
fn plugin_exports_resolve_the_attribute_outside_the_callers_scope() {
    assert_eq!(acacia_editor_plugin_abi(), crate::native::ABI_VERSION);
}
