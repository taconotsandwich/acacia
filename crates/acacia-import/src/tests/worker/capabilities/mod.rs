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

#[test]
fn capability_validation_rejects_unknown_engine_packages() {
    let packages = ["acacia-test-import-not-registered".to_string()];
    let error =
        validate_engine_package_capabilities_with(&packages, "").expect_err("unknown engine package must be rejected");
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
    validate_engine_package_capabilities_with(&fixture, "").expect("explicit fixture package should be accepted");

    let unknown = ["acacia-test-import-not-registered".to_string()];
    assert_eq!(
        validate_engine_package_capabilities_with(&unknown, ""),
        Err(WorkerEnginePackageCapabilityError::UnknownEnginePackage {
            package: unknown[0].clone(),
        })
    );
}

#[test]
fn runtime_capability_validation_checks_compiled_packages() {
    let error = super::validate_engine_package_capabilities(&["acacia-test-import-not-registered".to_string()])
        .expect_err("unknown engine package must fail against compiled package list");
    assert!(matches!(
        error,
        WorkerEnginePackageCapabilityError::UnknownEnginePackage { .. }
    ));
}
