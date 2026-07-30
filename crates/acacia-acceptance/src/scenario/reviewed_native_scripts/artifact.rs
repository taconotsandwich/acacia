use serde::{Deserialize, Serialize};

pub(in crate::scenario) const RESULT_FILE: &str = "native-worker-result.json";
pub(in crate::scenario) const RESULT_LIMIT: u64 = 64 * 1024;
pub(in crate::scenario) const RESULT_SCHEMA: &str = "acacia-native-script-scenario-result";
pub(in crate::scenario) const RESULT_VERSION: u32 = 1;
pub(in crate::scenario) const WORKER_ROOT_ENV: &str = "ACACIA_ACCEPTANCE_NATIVE_WORKER_ROOT";
pub(in crate::scenario) const WORKER_RESULT_ENV: &str = "ACACIA_ACCEPTANCE_NATIVE_WORKER_RESULT";
pub(in crate::scenario) const WORKER_PLUGIN_ENV: &str =
    "ACACIA_ACCEPTANCE_NATIVE_WORKER_PLUGIN_ROOT";
pub(in crate::scenario) const WORKER_PROBE_ENV: &str = "ACACIA_ACCEPTANCE_NATIVE_WORKER_PROBE_PATH";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::scenario) enum NativeWorkerCase {
    Lifecycle,
}

impl NativeWorkerCase {
    pub(in crate::scenario) const fn helper_name(self) -> &'static str {
        match self {
            Self::Lifecycle => {
                "scenario::tests::scripting_persistence_network::native_scripts::formal_worker::\
                 reviewed_native_lifecycle_worker"
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct NativeWorkerArtifact {
    pub(in crate::scenario) schema: String,
    pub(in crate::scenario) version: u32,
    pub(in crate::scenario) case: NativeWorkerCase,
    pub(in crate::scenario) worker: NativeCodeArtifact,
    pub(in crate::scenario) probe: NativeCodeArtifact,
    pub(in crate::scenario) abi_marker: u32,
    pub(in crate::scenario) runtime: NativeRuntimeArtifact,
    pub(in crate::scenario) result: NativeLifecycleArtifact,
    pub(in crate::scenario) teardown: NativeTeardownArtifact,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct NativeCodeArtifact {
    pub(in crate::scenario) path: String,
    pub(in crate::scenario) byte_length: u64,
    pub(in crate::scenario) sha256: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct NativeRuntimeArtifact {
    pub(in crate::scenario) fixed_timestep_seconds_bits: u32,
    pub(in crate::scenario) entered_frame: u64,
    pub(in crate::scenario) completed_frame: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct NativeLifecycleArtifact {
    pub(in crate::scenario) trace: String,
    pub(in crate::scenario) scripted_entity_count: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct NativeTeardownArtifact {
    pub(in crate::scenario) play_exited: bool,
}

impl NativeWorkerArtifact {
    pub(in crate::scenario) fn validate_header(
        &self,
        expected_case: NativeWorkerCase,
    ) -> Result<(), String> {
        if self.schema != RESULT_SCHEMA {
            return Err(format!(
                "native worker schema `{}` is not `{RESULT_SCHEMA}`",
                self.schema
            ));
        }
        if self.version != RESULT_VERSION {
            return Err(format!(
                "native worker version {} is not {RESULT_VERSION}",
                self.version
            ));
        }
        if self.case != expected_case {
            return Err(format!(
                "native worker returned {:?} for {expected_case:?}",
                self.case
            ));
        }
        if !self.teardown.play_exited {
            return Err("native worker did not publish completed play teardown".to_owned());
        }
        Ok(())
    }
}
