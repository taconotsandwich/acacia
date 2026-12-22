use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use acacia_editor_protocol::jobs::{Job, JobId, JobStore};
use sha2::{Digest, Sha256};

pub(super) fn acacia_bin() -> &'static str {
    env!("CARGO_BIN_EXE_acacia")
}

/// Where a project keeps its job records.
pub(super) const JOB_RECORDS: &str = ".acacia/editor/jobs";

/// The job record the one command run in `project` left.
pub(super) fn recorded_job(project: &Path) -> Option<Job> {
    let sessions = fs::read_dir(project.join(JOB_RECORDS))
        .ok()?
        .map(|session| session.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    assert!(sessions.len() <= 1, "{sessions:?}");
    JobStore::read(project, JobId::new(sessions.first()?, 1).as_str())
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
