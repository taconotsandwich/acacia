use std::{
    fmt,
    path::PathBuf,
    time::{Duration, Instant},
};

use acacia_test::TestHost;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ParseTestTargetError {
    Unknown { value: String },
}

impl fmt::Display for ParseTestTargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown { .. } => f.write_str("test target must be native, web, android, or ios-simulator"),
        }
    }
}

impl std::error::Error for ParseTestTargetError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ParseTestRuntimeError {
    Unknown { value: String },
}

impl fmt::Display for ParseTestRuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown { .. } => f.write_str("managed runtime must be default, coreclr, or nativeaot"),
        }
    }
}

impl std::error::Error for ParseTestRuntimeError {}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TestTarget {
    #[default]
    Native,
    Web,
    Android,
    IosSimulator,
}
impl TestTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Web => "web",
            Self::Android => "android",
            Self::IosSimulator => "ios-simulator",
        }
    }
}
impl std::str::FromStr for TestTarget {
    type Err = ParseTestTargetError;
    fn from_str(value: &str) -> Result<Self, ParseTestTargetError> {
        match value {
            "native" => Ok(Self::Native),
            "web" => Ok(Self::Web),
            "android" => Ok(Self::Android),
            "ios-simulator" => Ok(Self::IosSimulator),
            _ => Err(ParseTestTargetError::Unknown {
                value: value.to_owned(),
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TestRuntime {
    #[default]
    Default,
    Coreclr,
    Nativeaot,
}
impl TestRuntime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Coreclr => "coreclr",
            Self::Nativeaot => "nativeaot",
        }
    }
}
impl std::str::FromStr for TestRuntime {
    type Err = ParseTestRuntimeError;
    fn from_str(value: &str) -> Result<Self, ParseTestRuntimeError> {
        match value {
            "default" => Ok(Self::Default),
            "coreclr" => Ok(Self::Coreclr),
            "nativeaot" => Ok(Self::Nativeaot),
            _ => Err(ParseTestRuntimeError::Unknown {
                value: value.to_owned(),
            }),
        }
    }
}

pub const DEFAULT_BUILD_TIMEOUT: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, Debug)]
pub struct TestBuildRequest {
    pub host: TestHost,
    pub target: TestTarget,
    pub runtime: TestRuntime,
    pub timeout: Duration,
}

impl Default for TestBuildRequest {
    fn default() -> Self {
        Self {
            host: TestHost::default(),
            target: TestTarget::default(),
            runtime: TestRuntime::default(),
            timeout: DEFAULT_BUILD_TIMEOUT,
        }
    }
}

impl TestBuildRequest {
    pub fn deadline(self) -> Result<Instant, acacia_test::TestFailure> {
        if self.timeout.is_zero() {
            return Err(acacia_test::TestFailure::new(
                acacia_test::FailureKind::Setup,
                "project test build timeout must be positive",
            ));
        }
        Instant::now().checked_add(self.timeout).ok_or_else(|| {
            acacia_test::TestFailure::new(
                acacia_test::FailureKind::Setup,
                "project test build timeout exceeds the monotonic clock range",
            )
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TestImage {
    pub target: TestTarget,
    pub artifact: PathBuf,
    pub executable: Option<PathBuf>,
    pub bundle_id: Option<String>,
}
impl TestImage {
    pub fn native(executable: PathBuf) -> Self {
        Self {
            target: TestTarget::Native,
            artifact: executable.clone(),
            executable: Some(executable),
            bundle_id: None,
        }
    }
}
