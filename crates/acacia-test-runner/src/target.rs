use std::path::PathBuf;

use acacia_test::TestHost;
use serde::{Deserialize, Serialize};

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
    type Err = String;
    fn from_str(value: &str) -> Result<Self, String> {
        match value {
            "native" => Ok(Self::Native),
            "web" => Ok(Self::Web),
            "android" => Ok(Self::Android),
            "ios-simulator" => Ok(Self::IosSimulator),
            _ => Err("test target must be native, web, android, or ios-simulator".into()),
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
    type Err = String;
    fn from_str(value: &str) -> Result<Self, String> {
        match value {
            "default" => Ok(Self::Default),
            "coreclr" => Ok(Self::Coreclr),
            "nativeaot" => Ok(Self::Nativeaot),
            _ => Err("managed runtime must be default, coreclr, or nativeaot".into()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TestBuildRequest {
    pub host: TestHost,
    pub target: TestTarget,
    pub runtime: TestRuntime,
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
