use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum TestOptionsError {
    InvalidDelta { field: &'static str, value: f32 },
    ZeroBudget { max_frames: u64, timeout_ms: u64 },
}

impl fmt::Display for TestOptionsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDelta { field, .. } => {
                write!(f, "{field} must be finite and between 0.00001 and 0.1 seconds")
            }
            Self::ZeroBudget { .. } => f.write_str("max_frames and timeout_ms must be greater than zero"),
        }
    }
}

impl std::error::Error for TestOptionsError {}

#[derive(Clone, Debug, PartialEq)]
pub enum TestDescriptorError {
    EmptyIdentity,
    InvalidOptions { id: String, source: TestOptionsError },
}

impl fmt::Display for TestDescriptorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyIdentity => f.write_str("a test requires a nonempty id and name"),
            Self::InvalidOptions { id, source } => write!(f, "{id}: {source}"),
        }
    }
}

impl std::error::Error for TestDescriptorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidOptions { source, .. } => Some(source),
            Self::EmptyIdentity => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SourceLocation {
    pub file: String,
    pub line: u32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TestHost {
    #[default]
    App,
    Editor,
    Player,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TestPresentation {
    #[default]
    Headless,
    Offscreen,
    Windowed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TestGpuAdapter {
    Hardware,
    Software,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TestLanguage {
    Rust,
    Csharp,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct TestOptions {
    pub fixture: String,
    pub host: TestHost,
    pub presentation: TestPresentation,
    pub gpu_adapter: Option<TestGpuAdapter>,
    pub requires: Vec<String>,
    pub frame_delta_secs: f32,
    pub fixed_delta_secs: Option<f32>,
    pub max_frames: u64,
    pub timeout_ms: u64,
    pub tags: Vec<String>,
}

impl Default for TestOptions {
    fn default() -> Self {
        Self {
            fixture: String::new(),
            host: TestHost::App,
            presentation: TestPresentation::Headless,
            gpu_adapter: None,
            requires: Vec::new(),
            frame_delta_secs: 1.0 / 60.0,
            fixed_delta_secs: None,
            max_frames: 600,
            timeout_ms: 30_000,
            tags: Vec::new(),
        }
    }
}

impl TestOptions {
    pub fn validate(&self) -> Result<(), TestOptionsError> {
        for (field, delta) in [
            ("frame_delta_secs", Some(self.frame_delta_secs)),
            ("fixed_delta_secs", self.fixed_delta_secs),
        ] {
            if let Some(delta) = delta
                && (!delta.is_finite() || !(1.0e-5..=0.1).contains(&delta))
            {
                return Err(TestOptionsError::InvalidDelta { field, value: delta });
            }
        }
        if self.max_frames == 0 || self.timeout_ms == 0 {
            return Err(TestOptionsError::ZeroBudget {
                max_frames: self.max_frames,
                timeout_ms: self.timeout_ms,
            });
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TestDescriptor {
    pub id: String,
    pub name: String,
    pub language: TestLanguage,
    pub source: SourceLocation,
    #[serde(default)]
    pub options: TestOptions,
    #[serde(default)]
    pub covers: Vec<String>,
    #[serde(default)]
    pub parameters: Vec<Value>,
}

impl TestDescriptor {
    pub fn validate(&self) -> Result<(), TestDescriptorError> {
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err(TestDescriptorError::EmptyIdentity);
        }
        self.options
            .validate()
            .map_err(|source| TestDescriptorError::InvalidOptions {
                id: self.id.clone(),
                source,
            })
    }
}
