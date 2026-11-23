use super::{WorkerEnginePackageCapabilityError, validate_engine_package_capabilities_with};

#[test]
fn capability_validation_covers_behavior_only_packages() {
    for package in ["acacia-animation3d", "acacia-graph"] {
        let packages = [package.to_string()];
        let error = validate_engine_package_capabilities_with(&packages, "acacia-core")
            .expect_err("behavior-changing package must require its import feature");
        assert_eq!(
            error,
            WorkerEnginePackageCapabilityError::UncompiledPackage {
                package: package.to_string(),
                features: package.to_string(),
            }
        );
    }
}

#[cfg(not(feature = "acacia-import-aseprite"))]
#[test]
fn compiled_worker_rejects_requested_feature_it_does_not_contain() {
    let packages = [
        "acacia-core".to_string(),
        "acacia-import-aseprite".to_string(),
    ];
    let error = super::validate_engine_package_capabilities(&packages)
        .expect_err("feature-poor worker must reject Aseprite capability");
    assert_eq!(
        error,
        WorkerEnginePackageCapabilityError::UncompiledPackage {
            package: "acacia-import-aseprite".to_string(),
            features: "acacia-import-aseprite".to_string(),
        }
    );
}

#[cfg(feature = "acacia-import-aseprite")]
#[test]
fn compiled_worker_accepts_a_package_it_contains() {
    let packages = ["acacia-import-aseprite".to_string()];
    super::validate_engine_package_capabilities(&packages)
        .expect("the worker is compiled with Aseprite import");
}

#[test]
fn capability_validation_rejects_unknown_engine_packages() {
    let packages = ["acacia-test-import-not-registered".to_string()];
    let error = validate_engine_package_capabilities_with(&packages, "")
        .expect_err("unknown engine package must be rejected");
    assert_eq!(
        error,
        WorkerEnginePackageCapabilityError::UnknownEnginePackage {
            package: packages[0].clone(),
        }
    );
}

#[cfg(feature = "import-worker-fixtures")]
#[test]
fn capability_validation_permits_only_explicit_fixture_packages() {
    let fixture = [super::super::test_importers::PACKAGE_MULTI_OUTPUT.to_string()];
    validate_engine_package_capabilities_with(&fixture, "")
        .expect("explicit fixture package should be accepted");

    let unknown = ["acacia-test-import-not-registered".to_string()];
    assert_eq!(
        validate_engine_package_capabilities_with(&unknown, ""),
        Err(WorkerEnginePackageCapabilityError::UnknownEnginePackage {
            package: unknown[0].clone(),
        })
    );
}
