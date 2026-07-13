use std::path::{Path, PathBuf};

pub fn fbx_import_settings_path(path: &Path) -> PathBuf {
    path.with_extension("fbximport")
}
