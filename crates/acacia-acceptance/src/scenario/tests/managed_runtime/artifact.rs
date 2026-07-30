use serde::{Deserialize, Serialize};

use acacia_validation::EvidenceDigest;

pub(super) const RESULT_SCHEMA: &str = "acacia-managed-scenario-result";
pub(super) const RESULT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ManagedWorkerCase {
    AbiReadiness,
    Lifecycle,
    FieldBoundary,
}

impl ManagedWorkerCase {
    pub(super) const fn helper_name(self) -> &'static str {
        match self {
            Self::AbiReadiness => {
                "scenario::tests::managed_runtime::abi::managed_abi_readiness_worker"
            }
            Self::Lifecycle => {
                "scenario::tests::managed_runtime::lifecycle::managed_lifecycle_worker"
            }
            Self::FieldBoundary => {
                "scenario::tests::managed_runtime::fields::managed_field_boundary_worker"
            }
        }
    }

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::AbiReadiness => "abi-readiness",
            Self::Lifecycle => "lifecycle",
            Self::FieldBoundary => "field-boundary",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManagedWorkerArtifact {
    pub schema: String,
    pub version: u32,
    pub case: ManagedWorkerCase,
    pub producer: ManagedProducerArtifact,
    pub result: ManagedWorkerResult,
    pub teardown: ManagedTeardownArtifact,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManagedProducerArtifact {
    pub dotnet: ManagedExternalFileArtifact,
    pub sdk_version: String,
    pub sdk_path: String,
    pub hostfxr_version: String,
    pub runtime_version: String,
    pub runtime_path: String,
    pub toolchain_files: Vec<ManagedExternalFileArtifact>,
    pub files: Vec<ManagedProducerFileArtifact>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManagedExternalFileArtifact {
    pub path: String,
    pub byte_length: u64,
    pub digest: EvidenceDigest,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManagedProducerFileArtifact {
    pub role: String,
    pub path: String,
    pub byte_length: u64,
    pub digest: EvidenceDigest,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManagedTeardownArtifact {
    pub detached_scripts: usize,
    pub managed_play_loaded: bool,
    pub script_dispatch_ready: bool,
    pub data_dispatch_present: bool,
    pub play_dispatch_present: bool,
    pub managed_store_entries: usize,
    pub script_registration_staged: bool,
    pub lifecycle_registration_staged: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(super) enum ManagedWorkerResult {
    AbiReadiness {
        abi_version: i32,
        managed_play_loaded: bool,
        script_dispatch_ready: bool,
        data_dispatch_ready: bool,
        play_dispatch_ready: bool,
        engine_assembly: ManagedProducerFileArtifact,
    },
    Lifecycle {
        trace: Vec<String>,
        entity_alive_after_second_update: bool,
        attachment_alive_after_second_update: bool,
    },
    FieldBoundary {
        script_type_name: String,
        script_type_id: u64,
        layout_fingerprint: u64,
        blob_size: u32,
        blob_alignment: u32,
        fixed_fields: Vec<FieldIdentityArtifact>,
        dynamic_fields: Vec<FieldIdentityArtifact>,
        managed_health: i32,
        managed_speed_bits: u32,
        managed_label: String,
        native_health: i32,
        native_speed_bits: u32,
        native_label: String,
        negative_controls: Vec<ManagedNegativeControlArtifact>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FieldIdentityArtifact {
    pub name: String,
    pub type_tag: u8,
    pub offset: Option<u32>,
    pub dynamic_kind: Option<u8>,
    pub element_tag: Option<u8>,
    pub key_tag: Option<u8>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManagedNegativeControlArtifact {
    pub control_id: String,
    pub error_class: String,
    pub error_message: String,
    pub state_before: EvidenceDigest,
    pub state_after: EvidenceDigest,
}

impl ManagedWorkerArtifact {
    pub(super) fn new(
        case: ManagedWorkerCase,
        producer: ManagedProducerArtifact,
        result: ManagedWorkerResult,
        teardown: ManagedTeardownArtifact,
    ) -> Self {
        Self {
            schema: RESULT_SCHEMA.to_owned(),
            version: RESULT_VERSION,
            case,
            producer,
            result,
            teardown,
        }
    }

    pub(super) fn validate_header(&self, expected_case: ManagedWorkerCase) -> Result<(), String> {
        if self.schema != RESULT_SCHEMA {
            return Err(format!(
                "managed worker schema `{}` is not `{RESULT_SCHEMA}`",
                self.schema
            ));
        }
        if self.version != RESULT_VERSION {
            return Err(format!(
                "managed worker version {} is not {RESULT_VERSION}",
                self.version
            ));
        }
        if self.case != expected_case {
            return Err(format!(
                "managed worker returned {:?} for {:?}",
                self.case, expected_case
            ));
        }
        self.teardown.validate()
    }
}

impl ManagedTeardownArtifact {
    fn validate(&self) -> Result<(), String> {
        if self.managed_play_loaded
            || self.script_dispatch_ready
            || self.data_dispatch_present
            || self.play_dispatch_present
            || self.managed_store_entries != 0
            || self.script_registration_staged
            || self.lifecycle_registration_staged
        {
            return Err(format!(
                "managed worker published incomplete teardown: {self:?}"
            ));
        }
        Ok(())
    }
}
