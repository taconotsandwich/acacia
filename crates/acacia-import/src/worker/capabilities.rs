use acacia_engine_packages::{
    CargoFeatureContext, UncompiledPackage, first_uncompiled_package, package_spec,
};

pub(super) fn validate_engine_package_capabilities(
    engine_packages: &[String],
) -> Result<(), WorkerEnginePackageCapabilityError> {
    validate_engine_package_capabilities_with(
        engine_packages,
        env!("ACACIA_COMPILED_ENGINE_PACKAGES"),
    )
}

/// Validates `engine_packages` against a worker compiled with `compiled`, the
/// package list its build script reports.
fn validate_engine_package_capabilities_with(
    engine_packages: &[String],
    compiled: &str,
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
    }
    match first_uncompiled_package(
        CargoFeatureContext::Import,
        compiled,
        engine_packages.iter().map(String::as_str),
    ) {
        Some(UncompiledPackage { package, features }) => {
            Err(WorkerEnginePackageCapabilityError::UncompiledPackage {
                package,
                features: features.join(", "),
            })
        }
        None => Ok(()),
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(super) enum WorkerEnginePackageCapabilityError {
    #[error("worker initialization names unknown engine package `{package}`")]
    UnknownEnginePackage { package: String },
    #[error(
        "engine package `{package}` requires import features `{features}`, which are not compiled into this worker"
    )]
    UncompiledPackage { package: String, features: String },
}

#[cfg(all(test, feature = "import-worker"))]
#[path = "../tests/worker/capabilities/mod.rs"]
mod tests;
