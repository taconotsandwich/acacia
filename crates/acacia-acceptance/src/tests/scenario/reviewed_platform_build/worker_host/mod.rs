
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

struct TestRoot(PathBuf);

impl TestRoot {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "acacia-android-cmd-identity-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root.canonicalize().unwrap())
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn child_identity_capture_accepts_a_windows_ndk_command_wrapper() {
    let root = TestRoot::new();
    let wrapper = root.0.join("aarch64-linux-android26-clang.cmd");
    fs::write(&wrapper, b"@echo off\r\nclang %*\r\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mut permissions = wrapper.metadata().unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&wrapper, permissions).unwrap();
    }

    let identity = capture_named_executable(&root.0, "aarch64-linux-android26-clang").unwrap();
    assert_eq!(identity.canonical_path(), wrapper.canonicalize().unwrap());
}
