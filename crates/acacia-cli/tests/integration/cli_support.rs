use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};

/// Stage the fixture import worker beside the `acacia` binary under test so
/// CLI invocations (`acacia test`, `acacia import`, `acacia build`) find it
/// through the normal sibling install layout.
pub(super) fn stage_cli_import_worker() {
    let source = PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture import worker"),
    );
    let destination = PathBuf::from(env!("CARGO_BIN_EXE_acacia"))
        .with_file_name(format!("acacia-import-worker{}", std::env::consts::EXE_SUFFIX));
    if destination.exists()
        && let (Ok(source_canonical), Ok(destination_canonical)) =
            (fs::canonicalize(&source), fs::canonicalize(&destination))
        && source_canonical == destination_canonical
    {
        return;
    }
    let parent = destination.parent().expect("CLI binary has a parent directory");
    static NONCE: AtomicUsize = AtomicUsize::new(0);
    let nonce = NONCE.fetch_add(1, Ordering::Relaxed);
    let staging = parent.join(format!(".acacia-import-worker-{}-{nonce}.tmp", std::process::id()));
    if let Err(error) = fs::copy(&source, &staging) {
        let _ = fs::remove_file(&staging);
        panic!("stage import worker {}: {error}", source.display());
    }
    if let Err(error) = fs::rename(&staging, &destination) {
        let _ = fs::remove_file(&staging);
        panic!("stage import worker {}: {error}", source.display());
    }
}

pub(super) fn acacia_bin() -> &'static str {
    env!("CARGO_BIN_EXE_acacia")
}

pub(super) fn decode_hex(encoded: &str) -> Vec<u8> {
    let hex: String = encoded.chars().filter(|ch| !ch.is_whitespace()).collect();
    assert_eq!(hex.len() % 2, 0, "hex input length must be even");
    (0..hex.len())
        .step_by(2)
        .map(|offset| {
            u8::from_str_radix(&hex[offset..offset + 2], 16)
                .unwrap_or_else(|error| panic!("invalid hex at byte {offset}: {error}"))
        })
        .collect()
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

pub(super) fn wait_until<T>(timeout: Duration, description: &str, mut probe: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(value) = probe() {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {timeout:?} waiting for {description}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(super) struct CargoLockSnapshot {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl CargoLockSnapshot {
    pub(super) fn capture(workspace: &Path) -> Self {
        let path = workspace.join("Cargo.lock");
        let bytes = fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        Self { path, bytes }
    }

    pub(super) fn assert_unchanged(&self) {
        let current = fs::read(&self.path).unwrap_or_else(|error| panic!("read {}: {error}", self.path.display()));
        assert_eq!(current, self.bytes, "test modified {}", self.path.display());
    }
}
