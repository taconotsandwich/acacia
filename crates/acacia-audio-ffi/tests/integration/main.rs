//! Domain FFI contract tests for the audio C ABI.
//!
//! The export table names every `#[unsafe(no_mangle)]` item the audio crates
//! declare. The scan is cfg-blind, so this target requires both dimensions --
//! with either one off, half the listener and source entry points would not
//! compile and the table rows guarding them would look unregistered.

use std::path::Path;

use acacia_audio_ffi::DOMAIN_FFI_EXPORTS;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;

#[test]
fn domain_table_registers_every_no_mangle_export() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for package in [
        "acacia-audio",
        "acacia-audio-core",
        "acacia-audio-codec",
        "acacia-audio-dsp",
        "acacia-audio-mixer",
        "acacia-audio-device",
        "acacia-audio-event",
        "acacia-audio-ffi",
    ] {
        let source_root = crates.join(package).join("src");
        let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
            .expect("the audio domain sources are readable");
        assert!(
            unregistered.is_empty(),
            "unregistered {package} FFI exports: {unregistered:?}"
        );
    }
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "audio");
}
