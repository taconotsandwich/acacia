//! A host's own decoders reach the registry, ahead of the software one.
//!
//! Installation is process-wide and happens once, so this is an integration
//! test rather than a unit one: a unit test that installed backends would
//! decide what every other test in the same binary decodes with.

mod support;

use std::sync::Arc;

use acacia_video::{
    default_registry, install_backends, BackendId, DecodeBackend, DecodeOptions, DecodeRequest,
    MemorySource, VideoCodec, VideoContainer,
};

use support::AcceptingBackend;

#[test]
fn an_installed_backend_is_enabled_preferred_over_the_software_one_and_installed_only_once() {
    install_backends(vec![
        Arc::new(AcceptingBackend::new(BackendId::WebCodecs)) as Arc<dyn DecodeBackend>
    ])
    .expect("the first installation of this process");

    let registry = default_registry().expect("the registry builds around the installed backend");
    let (_, selection) = registry
        .open(
            &DecodeRequest::new(VideoCodec::Av1, VideoContainer::WebM, 256, 256),
            MemorySource::new(vec![0u8; 16]),
            DecodeOptions::default(),
        )
        .expect("the installed backend accepts the request");

    assert_eq!(
        selection.chosen,
        BackendId::WebCodecs,
        "an installed backend that accepts must be chosen, or installing it changed nothing"
    );
    assert!(
        selection.declined.is_empty(),
        "nothing sits ahead of the installed backend: {:?}",
        selection.declined
    );

    let refused = install_backends(Vec::new()).expect_err("a second installation is refused");
    assert!(
        refused.to_string().contains("installed twice"),
        "the refusal must name the contradiction: {refused}"
    );
}
