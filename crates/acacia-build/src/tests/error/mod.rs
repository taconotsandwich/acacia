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
    assert_eq!(*converted, failure);
}

#[test]
fn build_error_stays_under_the_clippy_large_error_limit() {
    let size = std::mem::size_of::<BuildError>();
    assert!(
        size < 128,
        "BuildError is {size} bytes, at or over clippy's 128-byte result_large_err limit"
    );
}

#[test]
fn nativeaot_cancellation_preserves_the_supervisor_cleanup_result() {
    for sdk_error in [false, true] {
        let failure = acacia_process_supervisor::check_cancellation("fixture", None, &|| true).unwrap_err();
        let error = if sdk_error {
            acacia_scripting_build::NativeAotError::DotnetSdk(acacia_scripting_build::DotnetSdkError::Process(failure))
        } else {
            acacia_scripting_build::NativeAotError::Process(failure)
        };
        let BuildError::Process(error) = BuildError::from(error) else {
            panic!("NativeAOT cancellation lost its process error");
        };
        assert_eq!(error.kind, acacia_process_supervisor::ProcessRunErrorKind::Canceled);
        assert!(error.cleanup_complete);
    }
}

#[test]
fn importer_process_errors_preserve_the_build_deadline_and_cleanup_result() {
    use acacia_process_supervisor::ProcessRunErrorKind;
    for kind in [ProcessRunErrorKind::Canceled, ProcessRunErrorKind::Deadline] {
        let mut process = acacia_process_supervisor::check_cancellation("importer", None, &|| true).unwrap_err();
        process.kind = kind;
        process.cleanup_complete = false;
        process.stderr = b"worker descendant cleanup failed".to_vec();
        let failure = ImportFailure::new(
            ImportFailurePhase::Preparation,
            ImportFailureKind::ImporterUnavailable,
            acacia_asset::ImportTarget::default(),
            ImportFailureContext::Project {
                project_root: "/authored".into(),
            },
            process.to_string(),
        )
        .unwrap()
        .with_process(process.clone());
        let BuildError::Process(converted) = BuildError::from(failure) else {
            panic!("importer process failure lost its structured build classification");
        };
        assert_eq!(converted, process);
    }
}
#[cfg(feature = "acacia-rendering")]
#[test]
fn shader_process_failure_preserves_the_cleanup_outcome() {
    let expected = acacia_process_supervisor::ProcessRunError::cleanup_failure(
        "Metal shader compiler",
        "compiler child retained a pipe",
    );
    let actual = crate::error::BuildError::from(acacia_shader_aot::ShaderLibraryBuildError::Process(expected.clone()));
    assert!(matches!(actual, crate::error::BuildError::Process(error) if error == expected));
}

#[test]
fn a_wait_for_an_output_root_preserves_the_supervisor_cleanup_result() {
    for through_nativeaot in [false, true] {
        let failure = acacia_process_supervisor::check_cancellation("fixture", None, &|| true).unwrap_err();
        let output = acacia_scripting_build::DotnetOutputError::Process(failure);
        let error = if through_nativeaot {
            BuildError::from(acacia_scripting_build::NativeAotError::Output(output))
        } else {
            BuildError::from(output)
        };
        let BuildError::Process(error) = error else {
            panic!("an output root wait lost its process error");
        };
        assert_eq!(error.kind, acacia_process_supervisor::ProcessRunErrorKind::Canceled);
        assert!(error.cleanup_complete);
    }
}

#[test]
fn an_unusable_output_root_keeps_its_path_in_the_message() {
    let error = BuildError::from(acacia_scripting_build::DotnetOutputError::Io {
        root: "/engine/target/dotnet/filtered/key".into(),
        source: std::io::Error::other("denied"),
    });
    assert!(matches!(error, BuildError::DotnetOutput(_)));
    let message = error.to_string();
    assert!(message.contains("/engine/target/dotnet/filtered/key"), "{message}");
    assert!(message.contains("denied"), "{message}");
}
