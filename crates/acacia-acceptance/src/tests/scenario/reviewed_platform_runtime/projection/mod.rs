use acacia_validation::{
    EvidenceDigest,
    target_runtime::{PROTOCOL_VERSION, RESULT_SCHEMA},
};

use super::*;

#[test]
fn exact_external_result_projects_all_reviewed_observations() {
    let authority = authority();
    let result = exact_result(&authority);

    assert_eq!(
        project_result(&authority, &result),
        TargetRuntimeObservations {
            frame_count: 3,
            world_projection: EXPECTED_WORLD_OBSERVATION.to_owned(),
            package_provenance: EXPECTED_PACKAGE_OBSERVATION.to_owned(),
            device_provenance: EXPECTED_DEVICE_OBSERVATION.to_owned(),
        }
    );
}

#[test]
fn world_artifact_and_device_mutations_survive_as_independent_mismatches() {
    let authority = authority();
    let mut result = exact_result(&authority);
    result.frame_count = 2;
    result.world.roots[0] = TargetRuntimeRootProjection {
        name: "WrongProbe".to_owned(),
        enabled: false,
        semantic_counter: 99,
    };
    result.launched_package.digest = EvidenceDigest::from_bytes(b"wrong package");
    result.launched_package.byte_length = 0;
    result.launched_executable.file_name.clear();
    result.target = "android".to_owned();
    result.device_id = "other-device".to_owned();
    result.timestep_seconds_bits ^= 1;
    result.validate_protocol().unwrap();

    let observed = project_result(&authority, &result);
    assert_eq!(observed.frame_count, 2);
    assert!(
        observed
            .world_projection
            .contains("world projection differs")
    );
    assert!(
        observed
            .package_provenance
            .contains("producer identities differ")
    );
    assert!(
        observed
            .device_provenance
            .contains("lease projection differs")
    );
}

#[test]
fn structured_launch_failure_is_a_product_mismatch_not_a_protocol_error() {
    let authority = authority();
    let mut result = exact_result(&authority);
    result.launch_error = Some("runtime exited before frame one".to_owned());
    result.frame_count = 0;

    result.validate_protocol().unwrap();
    let observed = project_result(&authority, &result);
    assert_eq!(observed.frame_count, 0);
    assert_eq!(
        observed.world_projection,
        "target runtime launch failed: runtime exited before frame one"
    );
    assert_eq!(observed.package_provenance, EXPECTED_PACKAGE_OBSERVATION);
    assert_eq!(observed.device_provenance, EXPECTED_DEVICE_OBSERVATION);
}

fn authority() -> TargetRuntimeAuthority {
    TargetRuntimeAuthority {
        target: "windows".to_owned(),
        probe_id: "windows-actual-target-runner".to_owned(),
        device_id: "windows-device-17".to_owned(),
        timestep_seconds_bits: (1.0_f32 / 60.0).to_bits(),
        package: identity("probe.zip", b"package"),
        executable: identity("probe.exe", b"executable"),
    }
}

fn exact_result(authority: &TargetRuntimeAuthority) -> TargetRuntimeResult {
    TargetRuntimeResult {
        schema: RESULT_SCHEMA.to_owned(),
        version: PROTOCOL_VERSION,
        target: authority.target.clone(),
        probe_id: authority.probe_id.clone(),
        device_id: authority.device_id.clone(),
        timestep_seconds_bits: authority.timestep_seconds_bits,
        launch_error: None,
        frame_count: 3,
        world: expected_world_projection(),
        launched_package: authority.package.clone(),
        launched_executable: authority.executable.clone(),
    }
}

fn identity(file_name: &str, bytes: &[u8]) -> TargetRuntimeFileIdentity {
    TargetRuntimeFileIdentity {
        file_name: file_name.to_owned(),
        byte_length: bytes.len() as u64,
        digest: EvidenceDigest::from_bytes(bytes),
    }
}
