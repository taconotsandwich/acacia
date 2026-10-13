use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use acacia_file_lock::FileLock;

pub(crate) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("linkcheck crate should be nested under crates")
        .to_path_buf()
}

pub(crate) fn target_dir() -> PathBuf {
    match env::var_os("CARGO_TARGET_DIR") {
        Some(configured) => {
            let configured = PathBuf::from(configured);
            if configured.is_absolute() {
                configured
            } else {
                workspace_root().join(configured)
            }
        }
        None => workspace_root().join("target"),
    }
}

pub(crate) fn lock_cargo() -> FileLock {
    let target = target_dir();
    fs::create_dir_all(&target).expect("workspace target directory should be creatable");
    let lock_path = target.join("acacia-boot-linkcheck-cargo.lock");
    let lock = File::create(lock_path).expect("cargo build lock file should be creatable");
    FileLock::lock(lock).expect("cargo build lock should support exclusive locking")
}
