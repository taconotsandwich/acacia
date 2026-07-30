use std::path::Path;

#[cfg(test)]
use std::{fs::OpenOptions, io::Write as _, path::PathBuf};

use super::{GpuWorkerArtifact, GpuWorkerCase};
use crate::bounded_file::read_bounded_nofollow_regular_file;

pub(in crate::scenario) const RESULT_FILE: &str = "gpu-worker-result.json";
const RESULT_LIMIT: u64 = 64 * 1024;
pub(in crate::scenario) const WORKER_CASE_ENV: &str = "ACACIA_ACCEPTANCE_GPU_WORKER_CASE";
pub(in crate::scenario) const WORKER_RESULT_ENV: &str = "ACACIA_ACCEPTANCE_GPU_WORKER_RESULT";
pub(in crate::scenario) const GPU_CAPABILITY_ENV_VALUE: &str = "1";

pub(in crate::scenario) fn read_strict_result(
    path: &Path,
    filesystem_root: &Path,
    expected_case: GpuWorkerCase,
) -> Result<GpuWorkerArtifact, String> {
    if path != filesystem_root.join(RESULT_FILE) {
        return Err(format!(
            "GPU worker result path {} is not the scenario-owned canonical path",
            path.display()
        ));
    }
    let bytes = read_bounded_nofollow_regular_file(path, "GPU worker result", RESULT_LIMIT, None)
        .map_err(|error| error.to_string())?;
    if bytes.is_empty() {
        return Err(format!(
            "GPU worker result must have size 1..={RESULT_LIMIT}, observed 0"
        ));
    }
    decode(&bytes, expected_case)
}

fn decode(bytes: &[u8], expected_case: GpuWorkerCase) -> Result<GpuWorkerArtifact, String> {
    let artifact = serde_json::from_slice::<GpuWorkerArtifact>(bytes)
        .map_err(|error| format!("decode GPU worker result: {error}"))?;
    let canonical = serde_json::to_vec(&artifact)
        .map_err(|error| format!("canonicalize GPU worker result: {error}"))?;
    if canonical != bytes {
        return Err("GPU worker result is not canonical JSON".to_owned());
    }
    artifact.validate(expected_case)?;
    Ok(artifact)
}

#[cfg(test)]
pub(in crate::scenario) fn publish_worker_result(
    path: &Path,
    artifact: &GpuWorkerArtifact,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(artifact)
        .map_err(|error| format!("serialize GPU worker result: {error}"))?;
    if bytes.is_empty() || bytes.len() as u64 > RESULT_LIMIT {
        return Err(format!(
            "GPU worker result size {} is outside 1..={RESULT_LIMIT}",
            bytes.len()
        ));
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        options.custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW);
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("create GPU worker result: {error}"))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("persist GPU worker result: {error}"))
}

#[cfg(test)]
pub(in crate::scenario) fn worker_paths() -> (GpuWorkerCase, PathBuf) {
    let case = std::env::var_os(WORKER_CASE_ENV)
        .ok_or_else(|| "GPU worker case environment is absent".to_owned())
        .and_then(|value| GpuWorkerCase::parse(&value.to_string_lossy()))
        .expect("parse exact GPU worker case");
    let result_path = std::env::var_os(WORKER_RESULT_ENV)
        .map(PathBuf::from)
        .expect("GPU worker result path must be installed");
    (case, result_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_never_replaces_an_existing_result() {
        let root = tempfile::tempdir().unwrap();
        let result = root.path().join("result.json");
        std::fs::write(&result, b"retained").unwrap();
        let error = publish_worker_result(&result, &fixture_artifact()).unwrap_err();
        assert!(error.contains("create GPU worker result"), "{error}");
        assert_eq!(std::fs::read(&result).unwrap(), b"retained");
    }

    #[test]
    fn decoder_rejects_noncanonical_and_wrong_case_results() {
        let artifact = fixture_artifact();
        let canonical = serde_json::to_vec(&artifact).unwrap();
        assert_eq!(
            decode(&canonical, GpuWorkerCase::QuadrantReadback).unwrap(),
            artifact
        );

        let mut noncanonical = canonical.clone();
        noncanonical.push(b'\n');
        assert_eq!(
            decode(&noncanonical, GpuWorkerCase::QuadrantReadback).unwrap_err(),
            "GPU worker result is not canonical JSON"
        );
        assert!(decode(&canonical, GpuWorkerCase::ResizeIntegrity)
            .unwrap_err()
            .contains("returned QuadrantReadback"));
    }

    fn fixture_artifact() -> GpuWorkerArtifact {
        use acacia_gpu::DeviceClass;

        let identity =
            super::super::GpuIdentityArtifact::from_facts(&crate::CapabilityProbeFacts::Gpu {
                backend_id: 1,
                backend_name: "fixture-backend".to_owned(),
                adapter_backend_index: 0,
                adapter_name: "fixture-adapter".to_owned(),
                device_class: DeviceClass::Integrated,
                vendor_id: None,
                device_id: None,
                driver: None,
                selection_attempt_count: 1,
            })
            .unwrap();
        GpuWorkerArtifact::new(
            GpuWorkerCase::QuadrantReadback,
            "gpu-device".to_owned(),
            identity,
            super::super::GpuWorkerResult::QuadrantReadback {
                observation: crate::QuadrantReadbackObservation {
                    tight: projection(),
                    padded: projection(),
                },
            },
            super::super::GpuTeardownArtifact {
                remaining_texture_count: 0,
                device_lost: false,
                submission_drain_completed: true,
            },
        )
        .unwrap()
    }

    fn projection() -> crate::Rgba8ReadbackProjection {
        crate::Rgba8ReadbackProjection {
            width: 1,
            height: 1,
            bytes_per_row: 4,
            bytes: vec![1, 2, 3, 4],
        }
    }
}
