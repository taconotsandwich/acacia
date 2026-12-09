use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{TestCommand, TestDescriptor, TestFailure, TestOptions, TestResult, TestStatus};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum TestSessionRequest {
    Discover {
        project_root: PathBuf,
        #[serde(default)]
        gpu_adapter: Option<crate::TestGpuAdapter>,
    },
    Start {
        project_root: PathBuf,
        id: String,
        options: Box<TestOptions>,
        artifact_root: PathBuf,
        user_root: PathBuf,
        #[serde(default)]
        update_baselines: bool,
        /// The import worker executable an Editor case's project session
        /// starts, resolved by the host that runs the cases.
        #[serde(default)]
        import_worker: Option<PathBuf>,
    },
    Advance,
    Finish {
        cancel: bool,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum TestSessionResponse {
    Discovered { tests: Vec<TestDescriptor> },
    Progress { state: TestProgress },
    Finished { result: Box<TestResult> },
    Rejected { failure: TestFailure },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TestProgress {
    pub status: TestStatus,
    pub frames: u64,
    pub fixed_ticks: u64,
    pub failures: Vec<TestFailure>,
    pub commands: Vec<TestCommand>,
    #[serde(default)]
    pub logs: Vec<crate::TestLog>,
}
