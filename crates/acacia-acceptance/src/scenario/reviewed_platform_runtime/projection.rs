use acacia_validation::target_runtime::{
    TargetRuntimeFileIdentity, TargetRuntimeResult, TargetRuntimeRootProjection,
    TargetRuntimeWorldProjection,
};

use super::files::TargetRuntimeArtifacts;
use crate::TargetDeviceConfiguration;

const EXPECTED_WORLD_NAME: &str = "main";
const EXPECTED_ROOT_NAME: &str = "TargetRuntimeProbe";
const EXPECTED_SEMANTIC_COUNTER: u64 = 3;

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

pub(super) fn expected_world_projection() -> TargetRuntimeWorldProjection {
    TargetRuntimeWorldProjection {
        world_name: EXPECTED_WORLD_NAME.to_owned(),
        roots: vec![TargetRuntimeRootProjection {
            name: EXPECTED_ROOT_NAME.to_owned(),
            enabled: true,
            semantic_counter: EXPECTED_SEMANTIC_COUNTER,
        }],
    }
}

#[cfg(test)]
#[path = "../../tests/scenario/reviewed_platform_runtime/projection/mod.rs"]
mod tests;
