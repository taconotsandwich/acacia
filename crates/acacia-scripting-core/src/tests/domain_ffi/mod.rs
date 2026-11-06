use std::path::{Path, PathBuf};

use super::{
    DomainFfiExports, DomainFfiSymbol, no_mangle_exports_in_source, unregistered_domain_ffi_exports,
};

// Stand-ins for a domain crate's exports. Deliberately not `#[unsafe(no_mangle)]`:
// the table records addresses, and this crate must not grow FFI symbols that
// no API descriptor covers.
extern "C" fn sample_domain_first() -> u32 {
    1
}

extern "C" fn sample_domain_second(value: u32) -> u32 {
    value
}

crate::domain_ffi_exports! {
    domain: "sample",
    exports: [sample_domain_first, sample_domain_second],
}

const FIXTURE_SOURCE: &str = r#"
//! A domain crate source file.

#[unsafe(no_mangle)]
pub extern "C" fn fixture_export_first() -> u32 {
    1
}

/// Doc comment between the attribute and the item.
#[unsafe(no_mangle)]
// A line comment too.
#[cfg(feature = "acacia-tweening")]
pub unsafe extern "C" fn fixture_export_second(value: *mut u32) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub static FIXTURE_EXPORT_TABLE: u32 = 7;

pub extern "C" fn fixture_not_exported() -> u32 {
    2
}
"#;

fn scripting_core_sources() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

#[test]
fn the_table_lists_every_registered_export_in_declaration_order() {
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "sample");
    assert_eq!(DOMAIN_FFI_EXPORTS.len(), 2);
    assert!(!DOMAIN_FFI_EXPORTS.is_empty());
    assert_eq!(
        DOMAIN_FFI_EXPORTS.names().collect::<Vec<_>>(),
        vec!["sample_domain_first", "sample_domain_second"]
    );
    assert!(DOMAIN_FFI_EXPORTS.contains("sample_domain_second"));
    assert!(!DOMAIN_FFI_EXPORTS.contains("sample_domain_missing"));
}

#[test]
fn the_table_records_the_address_of_every_registered_item() {
    let addresses = DOMAIN_FFI_EXPORTS.addresses().collect::<Vec<_>>();
    assert_eq!(
        addresses,
        vec![
            sample_domain_first as *const () as usize,
            sample_domain_second as *const () as usize
        ]
    );
    assert!(addresses.iter().all(|address| *address != 0));
}

#[test]
fn retaining_the_table_visits_every_registered_address() {
    // The runtime retains this entry point with its existing `retain!` macro;
    // calling it here proves the generated body reaches the whole table.
    retain_domain_ffi_exports();
    assert_eq!(
        DOMAIN_FFI_EXPORTS.addresses().count(),
        DOMAIN_FFI_EXPORTS.symbols().len()
    );
}

#[test]
fn a_symbol_reports_its_own_name_and_address() {
    let symbol = DomainFfiSymbol::new("sample_domain_first", || {
        sample_domain_first as *const () as usize
    });
    assert_eq!(symbol.name(), "sample_domain_first");
    assert_eq!(symbol.address(), sample_domain_first as *const () as usize);
    assert!(format!("{symbol:?}").contains("sample_domain_first"));
}

#[test]
fn a_source_scan_finds_only_no_mangle_items() {
    assert_eq!(
        no_mangle_exports_in_source(FIXTURE_SOURCE),
        vec![
            "fixture_export_first",
            "fixture_export_second",
            "FIXTURE_EXPORT_TABLE"
        ]
    );
}

#[test]
fn a_source_scan_ignores_a_file_without_exports() {
    assert!(no_mangle_exports_in_source("pub fn ordinary() {}\n").is_empty());
}

#[test]
fn a_crate_scan_reports_the_exports_a_table_omits() {
    let empty = DomainFfiExports::new("empty", &[]);
    let unregistered = unregistered_domain_ffi_exports(&scripting_core_sources(), &empty)
        .expect("scripting-core sources are readable");

    for expected in [
        "acacia_clear_error",
        "acacia_get_last_error",
        "acacia_ffi_main_program_marker",
    ] {
        assert!(
            unregistered.iter().any(|name| name == expected),
            "crate scan must report the unregistered export `{expected}`"
        );
    }
    assert!(
        unregistered.windows(2).all(|pair| pair[0] < pair[1]),
        "crate scan must report sorted, deduplicated names"
    );
}

#[test]
fn a_crate_scan_reports_nothing_when_the_table_registers_every_export() {
    let sources = scripting_core_sources();
    let empty = DomainFfiExports::new("empty", &[]);
    let declared = unregistered_domain_ffi_exports(&sources, &empty)
        .expect("scripting-core sources are readable");
    assert!(!declared.is_empty());

    // A table registering everything the scan found leaves no remainder, which
    // is the state every domain crate asserts against its own sources.
    let symbols = declared
        .iter()
        .map(|name| DomainFfiSymbol::new(String::leak(name.clone()), || 0))
        .collect::<Vec<_>>();
    let complete = DomainFfiExports::new("complete", Vec::leak(symbols));
    assert!(
        unregistered_domain_ffi_exports(&sources, &complete)
            .expect("scripting-core sources are readable")
            .is_empty()
    );
}

#[test]
fn a_crate_scan_names_the_path_it_could_not_read() {
    let missing = scripting_core_sources().join("no-such-domain-crate");
    let error = unregistered_domain_ffi_exports(&missing, &DOMAIN_FFI_EXPORTS)
        .expect_err("a missing source root must fail the scan");
    assert_eq!(error.path(), missing.as_path());
    assert!(error.to_string().contains("no-such-domain-crate"));
}
