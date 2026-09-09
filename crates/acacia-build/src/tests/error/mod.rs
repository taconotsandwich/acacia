use super::*;
use acacia_import::{ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase};

#[test]
fn conversion_preserves_the_structured_import_failure() {
    let failure = ImportFailure::new(
        ImportFailurePhase::Publication,
        ImportFailureKind::StoreRejected,
        acacia_asset::ImportTarget::default(),
        ImportFailureContext::Project {
            project_root: "/project".to_string(),
        },
        "publication rejected",
    )
    .unwrap();

    let BuildError::Import(converted) = BuildError::from(failure.clone()) else {
        panic!("import failure converted through the wrong build error variant");
    };
    assert_eq!(converted, failure);
}

#[test]
fn nativeaot_cancellation_preserves_the_supervisor_cleanup_result() {
    for sdk_error in [false, true] {
        let failure =
            acacia_process_supervisor::check_cancellation("fixture", None, &|| true).unwrap_err();
        let error = if sdk_error {
            acacia_scripting_build::NativeAotError::DotnetSdk(
                acacia_scripting_build::DotnetSdkError::Process(failure),
            )
        } else {
            acacia_scripting_build::NativeAotError::Process(failure)
        };
        let BuildError::Process(error) = BuildError::from(error) else {
            panic!("NativeAOT cancellation lost its process error");
        };
        assert_eq!(
            error.kind,
            acacia_process_supervisor::ProcessRunErrorKind::Canceled
        );
        assert!(error.cleanup_complete);
    }
}
