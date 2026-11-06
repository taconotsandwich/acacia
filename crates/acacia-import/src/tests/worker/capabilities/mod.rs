use acacia_engine_packages::{CargoFeatureContext, cargo_features_for_package, catalog};

use super::{
    WorkerEnginePackageCapabilityError, compiled_import_feature,
    validate_engine_package_capabilities_with,
};

#[test]
fn catalog_import_features_have_worker_compile_switches() {
    for package in catalog() {
        for feature in cargo_features_for_package(CargoFeatureContext::Import, package.id) {
            assert!(
                compiled_import_feature(feature).is_some(),
                "engine package `{}` import feature `{feature}` has no worker compile switch",
                package.id
            );
        }
    }
}

#[test]
fn capability_validation_covers_behavior_only_packages() {
    for (package, required_feature) in [
        ("acacia-animation3d", "acacia-animation3d"),
        ("acacia-graph", "acacia-graph"),
    ] {
        let packages = [package.to_string()];
        let error = validate_engine_package_capabilities_with(&packages, |feature| {
            Some(feature != required_feature)
        })
        .expect_err("behavior-changing package must require its import feature");
        assert_eq!(
            error,
            WorkerEnginePackageCapabilityError::MissingImportFeature {
                package: package.to_string(),
                feature: required_feature.to_string(),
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
        WorkerEnginePackageCapabilityError::MissingImportFeature {
            package: "acacia-import-aseprite".to_string(),
            feature: "acacia-import-aseprite".to_string(),
        }
    );
}

#[test]
fn capability_validation_rejects_unknown_engine_packages() {
    let packages = ["acacia-test-import-not-registered".to_string()];
    let error = validate_engine_package_capabilities_with(&packages, |_| Some(true))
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
    validate_engine_package_capabilities_with(&fixture, |_| Some(true))
        .expect("explicit fixture package should be accepted");

    let unknown = ["acacia-test-import-not-registered".to_string()];
    assert_eq!(
        validate_engine_package_capabilities_with(&unknown, |_| Some(true)),
        Err(WorkerEnginePackageCapabilityError::UnknownEnginePackage {
            package: unknown[0].clone(),
        })
    );
}
