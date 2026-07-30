use super::{
    artifact::{
        expected_world_projection, TargetRuntimeFileIdentity, TargetRuntimeResult,
        TargetRuntimeWorldProjection,
    },
    files::TargetRuntimeArtifacts,
};
use crate::TargetDeviceConfiguration;

pub(super) const EXPECTED_WORLD_OBSERVATION: &str = "the exact reviewed frame and world projection";
pub(super) const EXPECTED_PACKAGE_OBSERVATION: &str =
    "launched package and executable lengths and digests equal their retained producer artifacts";
pub(super) const EXPECTED_DEVICE_OBSERVATION: &str =
    "execution target and device identity equal the retained target-device capability lease";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TargetRuntimeAuthority {
    target: String,
    probe_id: String,
    device_id: String,
    timestep_seconds_bits: u32,
    package: TargetRuntimeFileIdentity,
    executable: TargetRuntimeFileIdentity,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TargetRuntimeObservations {
    pub frame_count: u64,
    pub world_projection: String,
    pub package_provenance: String,
    pub device_provenance: String,
}

impl TargetRuntimeAuthority {
    pub(super) fn from_retained(
        configuration: &TargetDeviceConfiguration,
        artifacts: &TargetRuntimeArtifacts,
    ) -> Self {
        Self {
            target: configuration.target().as_str().to_owned(),
            probe_id: configuration.probe_id().to_owned(),
            device_id: configuration.device_id().to_owned(),
            timestep_seconds_bits: configuration.timestep_seconds_bits(),
            package: artifacts.package_identity().clone(),
            executable: artifacts.executable_identity().clone(),
        }
    }
}

pub(super) fn project_result(
    authority: &TargetRuntimeAuthority,
    result: &TargetRuntimeResult,
) -> TargetRuntimeObservations {
    TargetRuntimeObservations {
        frame_count: result.frame_count,
        world_projection: project_world(result),
        package_provenance: project_package(authority, result),
        device_provenance: project_device(authority, result),
    }
}

fn project_world(result: &TargetRuntimeResult) -> String {
    if let Some(error) = &result.launch_error {
        return format!("target runtime launch failed: {error}");
    }
    let expected = expected_world_projection();
    if result.world == expected {
        EXPECTED_WORLD_OBSERVATION.to_owned()
    } else {
        format!(
            "target runtime world projection differs: expected {}, observed {}",
            canonical_world(&expected),
            canonical_world(&result.world)
        )
    }
}

fn project_package(authority: &TargetRuntimeAuthority, result: &TargetRuntimeResult) -> String {
    if result.launched_package == authority.package
        && result.launched_executable == authority.executable
    {
        EXPECTED_PACKAGE_OBSERVATION.to_owned()
    } else {
        format!(
            "target runtime producer identities differ: expected package {:#?}, executable \
             {:#?}; observed package {:#?}, executable {:#?}",
            authority.package,
            authority.executable,
            result.launched_package,
            result.launched_executable
        )
    }
}

fn project_device(authority: &TargetRuntimeAuthority, result: &TargetRuntimeResult) -> String {
    if result.target == authority.target
        && result.probe_id == authority.probe_id
        && result.device_id == authority.device_id
        && result.timestep_seconds_bits == authority.timestep_seconds_bits
    {
        EXPECTED_DEVICE_OBSERVATION.to_owned()
    } else {
        format!(
            "target runtime lease projection differs: expected target {:?}, probe {:?}, device \
             {:?}, timestep bits {:#010x}; observed target {:?}, probe {:?}, device {:?}, \
             timestep bits {:#010x}",
            authority.target,
            authority.probe_id,
            authority.device_id,
            authority.timestep_seconds_bits,
            result.target,
            result.probe_id,
            result.device_id,
            result.timestep_seconds_bits
        )
    }
}

fn canonical_world(world: &TargetRuntimeWorldProjection) -> String {
    serde_json::to_string(world).expect("target-runtime world projection is serializable")
}

#[cfg(test)]
mod tests {
    use acacia_validation::EvidenceDigest;

    use super::*;
    use crate::scenario::reviewed_platform_runtime::artifact::{
        TargetRuntimeRootProjection, PROTOCOL_VERSION, RESULT_SCHEMA,
    };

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
        assert!(observed
            .world_projection
            .contains("world projection differs"));
        assert!(observed
            .package_provenance
            .contains("producer identities differ"));
        assert!(observed
            .device_provenance
            .contains("lease projection differs"));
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
}
