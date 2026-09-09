mod descriptor;
mod observation;
mod result;

pub use descriptor::{
    SourceLocation, TestDescriptor, TestHost, TestLanguage, TestOptions, TestPresentation,
};
pub use observation::Observation;
pub use result::{FailureKind, TestEvent, TestFailure, TestLog, TestResult, TestStatus};

#[cfg(test)]
mod tests;
