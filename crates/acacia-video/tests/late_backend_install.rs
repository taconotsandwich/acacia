//! Installing decoders after the registry exists is an error, not a no-op.
//!
//! Its own binary because it needs the opposite order to the installation
//! test, and the registry is built once per process.

mod support;

use std::sync::Arc;

use acacia_video::{default_registry, install_backends, BackendId, DecodeBackend};

use support::AcceptingBackend;

#[test]
fn installing_after_the_registry_was_built_is_refused_rather_than_silently_ignored() {
    default_registry().expect("the software registry builds");

    let refused = install_backends(vec![
        Arc::new(AcceptingBackend::new(BackendId::WebCodecs)) as Arc<dyn DecodeBackend>
    ])
    .expect_err("installing after the registry was built is refused");
    assert!(
        refused.to_string().contains("after the registry was built"),
        "the refusal must name the ordering fault: {refused}"
    );
}
