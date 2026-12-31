extern crate self as acacia_test;

mod aliases;
mod allocator;
mod command;
mod descriptor;
mod instance;
mod measure;
mod observation;
mod recording;
mod result;
mod session;
mod worker;

pub use descriptor::{
    SourceLocation, TestDescriptor, TestDescriptorError, TestGpuAdapter, TestHost, TestLanguage, TestOptions,
    TestOptionsError, TestPresentation,
};
pub use instance::{TestInstanceEvent, TestInstanceRole, TestInstanceSpec};
pub use measure::{MeasureBudget, MeasureBudgetError, MeasureOptions, MeasureOptionsError, Measurement};
pub use observation::Observation;
pub use recording::{InputRecording, InputRecordingError, RecordedInput};
pub use result::{FailureKind, TestEvent, TestFailure, TestLog, TestResult, TestStatus};

pub mod engine;
pub mod script;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

pub use aliases::fixture_aliases;
pub use command::{TestCommand, UITestAction};
mod ui;
pub use session::{TestProgress, TestSessionRequest, TestSessionResponse};
pub use ui::{TestWindow, UITestCanvas, UITestItem, UITestKey, UITestTarget, WindowTestAction};
pub use worker::{
    EVIDENCE_CHUNK_BYTES, EVIDENCE_MAX_FILE_BYTES, EVIDENCE_MAX_TRANSFER_BYTES, EvidenceFile, EvidenceRequest,
    EvidenceResponse, ProjectTestWorker, WorkerRequest, WorkerRequestEnvelope, WorkerResponse, WorkerResponseEnvelope,
};

#[cfg(test)]
#[path = "tests/protocol_tests/mod.rs"]
mod protocol_tests;

#[cfg(feature = "native")]
pub mod native;
#[cfg(feature = "native")]
pub use native::{ScriptTest, TestContext, TestInstance, TestStep};

#[cfg(feature = "native")]
pub use acacia_test_derive::{acacia_test, after_each, before_each};

// What `#[acacia_test]` expands to, which a game reaches as
// `acacia::__private::testing`. Not an API: its paths change with the macro.
#[cfg(feature = "native")]
#[doc(hidden)]
pub mod __private {
    pub use crate::TestOptions;
    pub use crate::native::metadata::parameter;
    pub use crate::native::{TEST_REGISTRATIONS, TestRegistration, registration_descriptor};
    pub use linkme;
    pub use serde_json;
}

mod snapshot;
pub use snapshot::{SnapshotDifference, SnapshotTolerance, SnapshotToleranceError, compare_snapshot};

mod image;
pub use image::{ImageTolerance, ImageToleranceError};
