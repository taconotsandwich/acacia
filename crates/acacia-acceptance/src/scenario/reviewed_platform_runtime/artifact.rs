use acacia_validation::EvidenceDigest;
use serde::{Deserialize, Serialize};

pub(super) const REQUEST_SCHEMA: &str = "acacia-target-runtime-request";
pub(super) const RESULT_SCHEMA: &str = "acacia-target-runtime-result";
pub(super) const PROTOCOL_VERSION: u32 = 1;
pub(super) const CONTROLLED_FRAME_COUNT: u64 = 3;

pub(super) const EXPECTED_WORLD_NAME: &str = "main";
pub(super) const EXPECTED_ROOT_NAME: &str = "TargetRuntimeProbe";
pub(super) const EXPECTED_SEMANTIC_COUNTER: u64 = 3;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TargetRuntimeFileIdentity {
    pub file_name: String,
    pub byte_length: u64,
    pub digest: EvidenceDigest,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TargetRuntimeInputArtifact {
    pub path: String,
    pub identity: TargetRuntimeFileIdentity,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TargetRuntimeRequest {
    pub schema: String,
    pub version: u32,
    pub target: String,
    pub probe_id: String,
    pub device_id: String,
    pub timestep_seconds_bits: u32,
    pub controlled_frame_count: u64,
    pub package: TargetRuntimeInputArtifact,
    pub executable: TargetRuntimeInputArtifact,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TargetRuntimeResult {
    pub schema: String,
    pub version: u32,
    pub target: String,
    pub probe_id: String,
    pub device_id: String,
    pub timestep_seconds_bits: u32,
    pub launch_error: Option<String>,
    pub frame_count: u64,
    pub world: TargetRuntimeWorldProjection,
    pub launched_package: TargetRuntimeFileIdentity,
    pub launched_executable: TargetRuntimeFileIdentity,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TargetRuntimeWorldProjection {
    pub world_name: String,
    pub roots: Vec<TargetRuntimeRootProjection>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TargetRuntimeRootProjection {
    pub name: String,
    pub enabled: bool,
    pub semantic_counter: u64,
}

impl TargetRuntimeRequest {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.schema != REQUEST_SCHEMA {
            return Err(format!(
                "target-runtime request schema `{}` is not `{REQUEST_SCHEMA}`",
                self.schema
            ));
        }
        if self.version != PROTOCOL_VERSION {
            return Err(format!(
                "target-runtime request version {} is not {PROTOCOL_VERSION}",
                self.version
            ));
        }
        if self.controlled_frame_count != CONTROLLED_FRAME_COUNT {
            return Err(format!(
                "target-runtime request controls {} frames instead of {CONTROLLED_FRAME_COUNT}",
                self.controlled_frame_count
            ));
        }
        require_text(&self.target, "target-runtime request target")?;
        require_text(&self.probe_id, "target-runtime request probe ID")?;
        require_text(&self.device_id, "target-runtime request device ID")?;
        validate_input(&self.package, "target-runtime package")?;
        validate_input(&self.executable, "target-runtime executable")
    }
}

impl TargetRuntimeResult {
    pub(super) fn validate_protocol(&self) -> Result<(), String> {
        if self.schema != RESULT_SCHEMA {
            return Err(format!(
                "target-runtime result schema `{}` is not `{RESULT_SCHEMA}`",
                self.schema
            ));
        }
        if self.version != PROTOCOL_VERSION {
            return Err(format!(
                "target-runtime result version {} is not {PROTOCOL_VERSION}",
                self.version
            ));
        }
        Ok(())
    }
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

fn validate_input(input: &TargetRuntimeInputArtifact, label: &str) -> Result<(), String> {
    require_text(&input.path, &format!("{label} path"))?;
    if !std::path::Path::new(&input.path).is_absolute() {
        return Err(format!("{label} path `{}` is not absolute", input.path));
    }
    validate_identity(&input.identity, label)
}

fn validate_identity(identity: &TargetRuntimeFileIdentity, label: &str) -> Result<(), String> {
    require_text(&identity.file_name, &format!("{label} file name"))?;
    if identity.byte_length == 0 {
        return Err(format!("{label} must not be empty"));
    }
    Ok(())
}

fn require_text(value: &str, label: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.trim() != value {
        Err(format!(
            "{label} must be nonempty and have no surrounding whitespace"
        ))
    } else {
        Ok(())
    }
}
