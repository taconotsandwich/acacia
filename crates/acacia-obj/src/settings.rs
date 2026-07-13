use std::path::{Path, PathBuf};

pub fn obj_import_settings_path(path: &Path) -> PathBuf {
    path.with_extension("objimport")
}
