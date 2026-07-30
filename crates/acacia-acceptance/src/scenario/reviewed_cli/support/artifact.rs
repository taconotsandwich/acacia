use serde::{Deserialize, Serialize};

use acacia_validation::EvidenceDigest;

pub(in crate::scenario) const RESULT_SCHEMA: &str = "acacia-platform-build-result";
pub(in crate::scenario) const RESULT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::scenario) enum PlatformBuildCase {
    AndroidRelease,
    WebRelease,
}

impl PlatformBuildCase {
    pub(in crate::scenario) const fn helper_name(self) -> &'static str {
        match self {
            Self::AndroidRelease => {
                "scenario::tests::build_package_platform::android::android_release_build_worker"
            }
            Self::WebRelease => {
                "scenario::tests::build_package_platform::web::web_release_build_worker"
            }
        }
    }

    pub(in crate::scenario) const fn as_str(self) -> &'static str {
        match self {
            Self::AndroidRelease => "android-release",
            Self::WebRelease => "web-release",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct PlatformBuildArtifact {
    pub schema: String,
    pub version: u32,
    pub case: PlatformBuildCase,
    pub toolchain_probe_id: String,
    pub toolchain_executable_identity: String,
    pub android_sdk_root: Option<String>,
    pub rust_target: String,
    pub profile: String,
    pub build_error: Option<String>,
    pub build_root: String,
    pub linked_root: String,
    pub bundle_root: String,
    pub linked_files: Vec<PlatformFileArtifact>,
    pub bundle_files: Vec<PlatformFileArtifact>,
    pub observations: Option<PlatformBuildObservations>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "target", rename_all = "kebab-case", deny_unknown_fields)]
pub(in crate::scenario) enum PlatformBuildObservations {
    Android {
        gradle_project: String,
        runtime_library_machine: String,
        runtime_library_provenance: String,
        staging_provenance: String,
    },
    Web {
        wasm_export: String,
        javascript_runtime_call: String,
        bundle_projection: String,
        managed_boot_script_count: u64,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct PlatformFileArtifact {
    pub path: String,
    pub byte_length: u64,
    pub digest: EvidenceDigest,
}

impl PlatformBuildArtifact {
    pub(in crate::scenario) fn validate_header(
        &self,
        expected_case: PlatformBuildCase,
    ) -> Result<(), String> {
        if self.schema != RESULT_SCHEMA {
            return Err(format!(
                "platform build schema `{}` is not `{RESULT_SCHEMA}`",
                self.schema
            ));
        }
        if self.version != RESULT_VERSION {
            return Err(format!(
                "platform build schema version {} is not {RESULT_VERSION}",
                self.version
            ));
        }
        if self.case != expected_case {
            return Err(format!(
                "platform build returned {:?} for {:?}",
                self.case, expected_case
            ));
        }
        if self.profile != "release" {
            return Err(format!(
                "platform build profile `{}` is not `release`",
                self.profile
            ));
        }
        let observations = self.observations.as_ref().ok_or_else(|| {
            "platform build result does not contain structural observations".to_owned()
        })?;
        if !matches!(
            (expected_case, observations),
            (
                PlatformBuildCase::AndroidRelease,
                PlatformBuildObservations::Android { .. }
            ) | (
                PlatformBuildCase::WebRelease,
                PlatformBuildObservations::Web { .. }
            )
        ) {
            return Err(format!(
                "platform build observation target differs from {expected_case:?}"
            ));
        }
        Ok(())
    }

    pub(in crate::scenario) fn observations(&self) -> Result<&PlatformBuildObservations, String> {
        self.observations
            .as_ref()
            .ok_or_else(|| "platform build result has no structural observations".to_owned())
    }
}
