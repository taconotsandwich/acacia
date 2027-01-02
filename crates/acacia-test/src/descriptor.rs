use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum TestOptionsError {
    #[error("{field} must be finite and between 0.00001 and 0.1 seconds")]
    InvalidDelta { field: &'static str, value: f32 },
    #[error("max_frames and timeout_ms must be greater than zero")]
    ZeroBudget { max_frames: u64, timeout_ms: u64 },
    #[error(
        "a test takes the place of one game of a plan: set both `plan` and `instance`, or neither \
         (plan `{plan}`, instance `{instance}`)"
    )]
    IncompletePlan { plan: String, instance: String },
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum TestDescriptorError {
    #[error("a test requires a nonempty id and name")]
    EmptyIdentity,
    #[error("{id}: {source}")]
    InvalidOptions {
        id: String,
        #[source]
        source: TestOptionsError,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SourceLocation {
    pub file: String,
    pub line: u32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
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
    /// The play plan of `<name>.acaprj` whose other games run beside the test, or empty.
    pub plan: String,
    /// The instance of `plan` the test takes the place of, or empty.
    pub instance: String,
    pub presentation: TestPresentation,
    pub gpu_adapter: Option<TestGpuAdapter>,
    pub requires: Vec<String>,
    pub frame_delta: f32,
    pub fixed_delta: Option<f32>,
    pub max_frames: u64,
    /// The seconds the clock moves each frame.
    pub timeout_ms: u64,
    /// How many games the test may have started and not stopped at one time.
    pub max_instances: u64,
    pub tags: Vec<String>,
}

impl Default for TestOptions {
    fn default() -> Self {
        Self {
            fixture: String::new(),
            host: TestHost::App,
            plan: String::new(),
            instance: String::new(),
            presentation: TestPresentation::Headless,
            gpu_adapter: None,
            requires: Vec::new(),
            frame_delta: 1.0 / 60.0,
            fixed_delta: None,
            max_frames: 600,
            timeout_ms: 30_000,
            max_instances: 8,
            tags: Vec::new(),
        }
    }
}

impl TestOptions {
    pub(crate) fn validate(&self) -> Result<(), TestOptionsError> {
        for (field, delta) in [
            ("frame_delta", Some(self.frame_delta)),
            ("fixed_delta", self.fixed_delta),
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
        if self.plan.is_empty() != self.instance.is_empty() {
            return Err(TestOptionsError::IncompletePlan {
                plan: self.plan.clone(),
                instance: self.instance.clone(),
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
