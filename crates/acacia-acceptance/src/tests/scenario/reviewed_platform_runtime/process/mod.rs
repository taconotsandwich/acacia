use acacia_validation::{
    target_runtime::{TargetRuntimeFileIdentity, RESULT_SCHEMA},
    EvidenceDigest,
};

use super::*;
use crate::scenario::reviewed_platform_runtime::projection::expected_world_projection;

#[test]
fn result_reader_rejects_noncanonical_json_without_prequalifying_observations() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("result.json");
    let result = TargetRuntimeResult {
        schema: RESULT_SCHEMA.to_owned(),
        version: PROTOCOL_VERSION,
        target: "windows".to_owned(),
        probe_id: "windows-actual-target-runner".to_owned(),
        device_id: "windows-device".to_owned(),
        timestep_seconds_bits: (1.0_f32 / 60.0).to_bits(),
        launch_error: None,
        frame_count: 2,
        world: expected_world_projection(),
        launched_package: identity("probe.zip", b"package"),
        launched_executable: identity("probe.exe", b"executable"),
    };
    let mut bytes = serde_json::to_vec(&result).unwrap();
    bytes.push(b'\n');
    std::fs::write(&path, bytes).unwrap();

    let error = read_result(&path).unwrap_err();
    assert!(error.contains("not exact canonical JSON"), "{error}");
}

fn identity(file_name: &str, bytes: &[u8]) -> TargetRuntimeFileIdentity {
    TargetRuntimeFileIdentity {
        file_name: file_name.to_owned(),
        byte_length: bytes.len() as u64,
        digest: EvidenceDigest::from_bytes(bytes),
    }
}
