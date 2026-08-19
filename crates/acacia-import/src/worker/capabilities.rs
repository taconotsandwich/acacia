use acacia_engine_packages::{cargo_features_for_package, package_spec, CargoFeatureContext};

pub(super) fn validate_engine_package_capabilities(
    engine_packages: &[String],
) -> Result<(), WorkerEnginePackageCapabilityError> {
    validate_engine_package_capabilities_with(engine_packages, compiled_import_feature)
}

fn validate_engine_package_capabilities_with(
    engine_packages: &[String],
    compiled_feature: impl Fn(&str) -> Option<bool>,
) -> Result<(), WorkerEnginePackageCapabilityError> {
    for package in engine_packages {
        if package_spec(package).is_none() {
            #[cfg(feature = "import-worker-fixtures")]
            if super::test_importers::is_fixture_package(package) {
                continue;
            }
            return Err(WorkerEnginePackageCapabilityError::UnknownEnginePackage {
                package: package.clone(),
            });
        }

        for feature in cargo_features_for_package(CargoFeatureContext::Import, package) {
            match compiled_feature(feature) {
                Some(true) => {}
                Some(false) => {
                    return Err(WorkerEnginePackageCapabilityError::MissingImportFeature {
                        package: package.clone(),
                        feature: (*feature).to_string(),
                    })
                }
                None => {
                    return Err(WorkerEnginePackageCapabilityError::UnmappedImportFeature {
                        package: package.clone(),
                        feature: (*feature).to_string(),
                    })
                }
            }
        }
    }
    Ok(())
}

fn compiled_import_feature(feature: &str) -> Option<bool> {
    macro_rules! compiled_features {
        ($($name:literal),+ $(,)?) => {
            match feature {
                $($name => Some(cfg!(feature = $name)),)+
                _ => None,
            }
        };
    }

    compiled_features!(
        "acacia-core",
        "scripting",
        "scripting-rs",
        "acacia-input",
        "acacia-rendering",
        "acacia-compute",
        "acacia-window",
        "acacia-rendering2d",
        "acacia-animation2d",
        "acacia-tilemap",
        "acacia-import-aseprite",
        "acacia-lighting2d",
        "acacia-post",
        "acacia-rendering3d",
        "acacia-import-gltf",
        "acacia-import-fbx",
        "acacia-import-obj",
        "acacia-terrain3d",
        "acacia-ui",
        "acacia-audio",
        "acacia-graph",
        "acacia-video",
        "acacia-physics2d",
        "acacia-physics3d",
        "acacia-cloth",
        "acacia-animation3d",
        "acacia-timeline",
        "acacia-tweening",
        "acacia-cameras",
        "acacia-navigation2d",
        "acacia-navigation3d",
        "acacia-networking",
        "acacia-http",
        "acacia-persistence",
        "acacia-behavior",
        "acacia-collections",
        "acacia-particles2d",
        "acacia-particles3d",
    )
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(super) enum WorkerEnginePackageCapabilityError {
    #[error("worker initialization names unknown engine package `{package}`")]
    UnknownEnginePackage { package: String },
    #[error(
        "engine package `{package}` requires import feature `{feature}`, but this worker has no capability mapping for it"
    )]
    UnmappedImportFeature { package: String, feature: String },
    #[error(
        "engine package `{package}` requires import feature `{feature}`, which is not compiled into this worker"
    )]
    MissingImportFeature { package: String, feature: String },
}

#[cfg(all(test, feature = "import-worker"))]
mod tests {
    use acacia_engine_packages::{cargo_features_for_package, catalog, CargoFeatureContext};

    use super::{
        compiled_import_feature, validate_engine_package_capabilities_with,
        WorkerEnginePackageCapabilityError,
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
}
