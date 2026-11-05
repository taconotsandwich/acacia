use std::{collections::BTreeSet, fs, path::Path};

use super::{inventory::read_bounded_artifact_file, local_registry::LocalRegistry};
use crate::{FixtureSourceKind, FixtureWorkspace, identify_fixture_source};

const FIXTURE_NAME: &str = "c11_package_registry";
const REGISTRY_FILE: &str = "registry.json";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct PublicationState {
    paths: BTreeSet<&'static str>,
}

pub(super) fn capture_publication_state(root: &Path) -> Result<PublicationState, String> {
    let mut state = PublicationState::default();
    for path in [
        "packages.lock",
        acacia_paths::PROJECT_MACHINE_LOCAL_DIR,
        ".c11-package-cache",
        ".acacia-build",
        ".acacia-staging",
        "build",
        "dist",
        "target",
    ] {
        let candidate = root.join(path);
        match fs::symlink_metadata(&candidate) {
            Ok(_) => {
                state.paths.insert(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "inspect package publication path {}: {error}",
                    candidate.display()
                ));
            }
        }
    }
    Ok(state)
}

pub(super) fn with_registry_workspace<T>(
    run: impl FnOnce(&Path, &LocalRegistry) -> Result<T, String>,
) -> Result<T, String> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let identity = identify_fixture_source(
        FIXTURE_NAME,
        FixtureSourceKind::Local,
        &manifest_dir.join("tests/fixtures"),
        &manifest_dir.join("../../samples"),
    )
    .map_err(|error| format!("capture local-registry fixture identity: {error}"))?;
    let workspace = FixtureWorkspace::copy_from_identity(&identity)
        .map_err(|error| format!("copy local-registry fixture: {error}"))?;
    let registry_path = workspace.working_root().join(REGISTRY_FILE);
    let registry_bytes = read_bounded_artifact_file(&registry_path, None)
        .map_err(|error| format!("read copied local registry: {error}"))?;
    let mut registry = LocalRegistry::load(&registry_path)?;
    registry.materialize_repositories(workspace.working_root())?;

    let outcome = run(workspace.working_root(), &registry);
    let repositories = registry.verify_repositories_unchanged();
    let registry_unchanged = read_bounded_artifact_file(&registry_path, None)
        .map_err(|error| format!("reread copied local registry: {error}"))
        .and_then(|after| {
            if after == registry_bytes {
                Ok(())
            } else {
                Err("immutable local registry bytes changed during scenario".to_owned())
            }
        });
    let scenario_root = workspace.scenario_root().to_owned();
    let removal = workspace
        .remove()
        .map_err(|error| format!("remove local-registry workspace: {error}"));
    let source = identity
        .validate_current_source()
        .map_err(|error| format!("validate local-registry source identity: {error}"));

    repositories?;
    registry_unchanged?;
    removal?;
    if scenario_root.exists() {
        return Err(format!(
            "local-registry scenario root still exists at {}",
            scenario_root.display()
        ));
    }
    source?;
    outcome
}
