use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn remove_if_present_ignores_missing_and_rejects_directories() {
    let sequence = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let unique = std::env::temp_dir().join(format!("acacia-author-remove-{}-{sequence}", std::process::id()));
    let _ = fs::remove_dir_all(&unique);
    fs::create_dir_all(&unique).expect("create temp dir");
    let _cleanup = Cleanup(unique.clone());

    assert!(remove_if_present(&unique.join("missing.mp4")).is_ok());
    assert!(remove_if_present(&unique).is_err());
}
