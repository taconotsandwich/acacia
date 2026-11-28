use super::RuntimePlayBackend;
use acacia_editor_play::PlayError;
use acacia_test::TestDescriptor;
use std::path::Path;

pub(super) fn has_scripts(root: &Path) -> bool {
    super::super::project_config::scripts_dir_has_runtime_config(
        &root.join(super::super::SCRIPTS_DIR),
    )
}

pub(super) fn discover(backend: &mut RuntimePlayBackend) -> Result<Vec<TestDescriptor>, PlayError> {
    acacia_test_host::discover_managed(backend).map_err(PlayError::backend)
}
