use acacia_editor_host::startup::paths::{
    resolve_default_project_path_from_executable, startup_project_path_from,
};
use std::path::PathBuf;

pub(super) fn startup_project_path() -> PathBuf {
    startup_project_path_from(
        std::env::args_os().skip(1),
        std::env::var_os("ACACIA_EDITOR_PROJECT"),
        || {
            resolve_default_project_path_from_executable(
                std::env::current_exe().ok().as_deref(),
                &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/sample-3d-minimal"),
            )
        },
    )
}
