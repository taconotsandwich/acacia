//! Domain FFI contract tests for the audio C ABI.
//!
//! The export table names every `#[unsafe(no_mangle)]` item the audio crates
//! declare. The scan is cfg-blind, so this target requires both dimensions --
//! with either one off, half the listener and source entry points would not
//! compile and the table rows guarding them would look unregistered.

#[path = "../../../acacia-audio/tests/support/wait.rs"]
mod workloads;

mod ambisonic_voice;
#[cfg(all(feature = "convolution", not(target_arch = "wasm32")))]
mod audio_parameters;
mod automation;
mod automation_effects;
mod automation_sends;
mod automation_transpose;
mod banks;
mod clip;
mod clock;
#[cfg(feature = "convolution")]
mod convolution;
mod discovery;
mod effects;
mod events;
mod geometry;
mod global;
mod granular;
mod inspection;
mod listener;
mod live_update;
mod memory;
mod midi;
mod midi_bank;
mod midi_devices;
mod midi_file;
mod midi_sampler;
mod mixer;
mod monitor;
mod multiband;
mod oscillator;
mod placement;
mod playback;
mod preset;
mod rooms;
mod routing;
mod schedule;
mod snapshots;
mod source;
mod source_attenuation;
mod source_graph;
mod source_graph_composition;
#[cfg(feature = "test-support")]
mod source_graph_replacement;
mod spatial;
mod spatializer;
mod stream_buffers;
mod support;
mod tape;
mod transport;
mod voice;
mod voice_mix;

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
        let mut unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
            .expect("the audio domain sources are readable");
        unregistered.sort();
        let expected: &[&str] = if package == "acacia-audio-ffi" && !cfg!(feature = "test-fixtures") {
            &["acacia_test_tween_audio_voice"]
        } else {
            &[]
        };
        assert_eq!(
            unregistered, expected,
            "unregistered {package} FFI exports: {unregistered:?}"
        );
    }
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "audio");
}
