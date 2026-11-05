use acacia_engine_packages::{CargoFeatureContext, cargo_features_for_package, package_spec};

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
                    });
                }
                None => {
                    return Err(WorkerEnginePackageCapabilityError::UnmappedImportFeature {
                        package: package.clone(),
                        feature: (*feature).to_string(),
                    });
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
        "acacia-terrain2d",
        "acacia-terrain3d",
        "acacia-tilemap3d",
        "acacia-ui",
        "acacia-audio",
        "acacia-graph",
        "acacia-video",
        "acacia-physics2d",
        "acacia-physics3d",
        "acacia-cloth",
        "acacia-environment3d",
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
        "acacia-water",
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
#[path = "../tests/worker/capabilities/mod.rs"]
mod tests;
