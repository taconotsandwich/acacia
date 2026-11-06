use super::*;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

#[test]
fn release_toolchain_probes_observe_build_cancellation_and_deadline() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("acacia.toml"),
        "[project]\nname = \"release-tool-control\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut context = crate::build::BuildContext::new(
        directory.path(),
        crate::BuildProfile::Release,
        crate::TargetPlatform::detect_host(),
    )
    .unwrap();
    let release = BuildReleaseSection {
        build_std: true,
        toolchain: Some("nightly".to_owned()),
        ..Default::default()
    };
    for kind in [ProcessRunErrorKind::Canceled, ProcessRunErrorKind::Deadline] {
        context.process_cancellation = Some(Arc::new(AtomicBool::new(
            kind == ProcessRunErrorKind::Canceled,
        )));
        context.process_deadline = (kind == ProcessRunErrorKind::Deadline).then(Instant::now);
        for worklet in [false, true] {
            let error = validate_release_build_config(
                &context,
                &release,
                worklet,
                BuildHostKind::Std,
                "std",
            )
            .unwrap_err();
            let CliError::Process(error) = error else {
                panic!("toolchain probe lost its build control failure: {error}");
            };
            assert_eq!(error.kind, kind);
            assert!(error.cleanup_complete);
        }
    }
}

#[test]
fn failed_probe_cleanup_is_preserved_instead_of_a_configuration_error() {
    let release = BuildReleaseSection {
        build_std: true,
        toolchain: Some("nightly".to_owned()),
        ..Default::default()
    };
    let mut failure =
        acacia_process_supervisor::check_cancellation("probe cleanup", None, &|| true).unwrap_err();
    failure.cleanup_complete = false;
    failure.stderr = b"descendant cleanup failed".to_vec();
    for worklet in [false, true] {
        let error = validate_release_build_config_with_probe(
            &release,
            worklet,
            BuildHostKind::Std,
            "std",
            |_| Err(CliError::Process(failure.clone())),
        )
        .unwrap_err();
        let CliError::Process(error) = error else {
            panic!("cleanup failure was replaced: {error}");
        };
        assert_eq!(error, failure);
    }
}
