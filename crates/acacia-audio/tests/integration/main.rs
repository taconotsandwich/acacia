//! FFI-surface tests for the audio domain.
//!
//! Each module here names the source module it covers. One further test holds
//! the domain FFI contract: the export table names every `#[unsafe(no_mangle)]` item
//! this crate declares. The scan is cfg-blind, so this target requires both
//! dimensions -- with either one off, half the listener and source entry points
//! would not compile and the table rows guarding them would look unregistered.

#[path = "../support/wait.rs"]
mod workloads;

use std::path::Path;

use acacia_audio::ffi::DOMAIN_FFI_EXPORTS;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;

mod ambisonic_voice;
#[cfg(all(feature = "convolution", not(target_arch = "wasm32")))]
mod audio_parameters;
mod audio_web;
mod audio_web_input;
mod audio_web_output;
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
#[cfg(not(target_arch = "wasm32"))]
mod midi_output;
mod midi_sampler;
mod mixer;
mod monitor;
mod multiband;
mod oscillator;
mod placement;
mod playback;
mod preset;
mod reverb_zones;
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
