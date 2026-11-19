//! What the shipping registry picks once this host installs its hardware.
//!
//! The conformance suite forces a backend, which answers what VideoToolbox
//! produces but says nothing about whether anything would ever reach it. This
//! asks the other question, through `default_registry` with no forcing: after
//! a host installs the backend, does the hardware decoder actually serve a
//! clip, and does the software one still stand behind it.
//!
//! Its own binary because installation is process-wide and happens once. It
//! runs only where the `apple-hardware-av1-decoder` probe found the decoder.

use std::sync::Arc;

use acacia_video::{BackendId, DecodeBackend, DecodeOptions, default_registry, install_backends};
use acacia_video_fixtures::conformance::committed_fixtures;

/// The smallest fixture whose coded size a hardware decoder will accept.
const FIXTURE: &str = "hardware_decode_256.webm";

#[test]
#[ignore = "requires the apple-hardware-av1-decoder capability"]
fn a_host_that_installs_this_backend_decodes_through_the_hardware_rather_than_through_rav1d() {
    let backend = acacia_video_videotoolbox::backend().expect(
        "requires the apple-hardware-av1-decoder capability: this target builds no VideoToolbox \
         backend to install",
    );
    install_backends(vec![backend as Arc<dyn DecodeBackend>])
        .expect("the first installation of this process");

    let registry = default_registry().expect("the registry builds around the installed backend");
    let fixture = committed_fixtures()
        .into_iter()
        .find(|fixture| fixture.name() == FIXTURE)
        .unwrap_or_else(|| panic!("the catalog carries {FIXTURE}"));

    let opened = registry.open(
        fixture.request(),
        fixture.source(),
        DecodeOptions::default(),
    );
    let Ok((mut decoder, selection)) = opened else {
        // A machine whose VideoToolbox declines AV1 is a real answer, and the
        // registry has nothing behind rav1d to fall to for a clip rav1d also
        // refuses, so this would be a genuine failure rather than an absence.
        panic!(
            "the installed registry refused a committed fixture: {opened:?}",
            opened = opened.err()
        );
    };

    println!("shipping registry chose {} for {FIXTURE}", selection.chosen);
    for declined in &selection.declined {
        println!("  passed over {declined}");
    }
    assert_eq!(
        selection.chosen,
        BackendId::VideoToolbox,
        "installing the hardware backend must put it ahead of the software one"
    );
    assert!(
        decoder.next_frame().is_ok_and(|frame| frame.is_some()),
        "the chosen hardware decoder produced no frame for {FIXTURE}"
    );
}
