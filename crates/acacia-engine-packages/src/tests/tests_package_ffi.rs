const ACACIA_SCRIPT_CS_PACKAGE_FFI_RS: &str = include_str!("../../../acacia-script-cs/src/package_ffi.rs");

#[test]
fn checked_in_package_ffi_links_match_catalog() {
    assert_eq!(
        ACACIA_SCRIPT_CS_PACKAGE_FFI_RS,
        package_ffi_links::package_ffi_links_source(),
        "crates/acacia-script-cs/src/package_ffi.rs drifted from catalog; run `just packages sync --write`"
    );
}
