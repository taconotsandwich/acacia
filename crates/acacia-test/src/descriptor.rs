use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum TestOptionsError {
    #[error("{field} must be finite and between 0.00001 and 0.1 seconds")]
    InvalidDelta { field: &'static str, value: f32 },
    #[error("max_frames and timeout_milliseconds must be greater than zero")]
    ZeroBudget { max_frames: u32, timeout_milliseconds: u32 },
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

impl SourceLocation {
    pub fn new(file: impl Into<String>, line: u32) -> Self {
        Self {
            file: file.into(),
            line,
        }
    }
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
#[non_exhaustive]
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

/// How one test case runs.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct TestOptions {
    pub fixture: String,
    pub host: TestHost,
    /// The play plan of `<name>.acaprj` whose other games run beside the test, or empty.
    pub plan: String,
    /// The instance of `plan` the test takes the place of, or empty.
    pub instance: String,
    pub presentation: TestPresentation,
    /// The adapter the runner asked for; a case does not choose one.
    pub(crate) gpu_adapter: Option<TestGpuAdapter>,
    pub requires: Vec<String>,
    /// The seconds the clock moves each frame.
    pub frame_delta: f32,
    /// The seconds of one fixed tick; `None` keeps the project's own.
    pub fixed_delta: Option<f32>,
    /// The frames the test may run for.
    pub max_frames: u32,
    /// The milliseconds the test may run for.
    pub timeout_milliseconds: u32,
    /// How many games the test may have started and not stopped at one time.
    pub max_instances: u32,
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
            timeout_milliseconds: 30_000,
            max_instances: 8,
            tags: Vec::new(),
        }
    }
}

impl TestOptions {
    /// Load the world `fixture` names before the test.
    pub fn with_fixture(mut self, fixture: impl Into<String>) -> Self {
        self.fixture = fixture.into();
        self
    }

    /// Run the test in `host`.
    pub fn with_host(mut self, host: TestHost) -> Self {
        self.host = host;
        self
    }

    /// Run the other games of `plan` beside the test. Set together with the instance.
    pub fn with_plan(mut self, plan: impl Into<String>) -> Self {
        self.plan = plan.into();
        self
    }

    /// Take the place of `instance` of the plan.
    pub fn with_instance(mut self, instance: impl Into<String>) -> Self {
        self.instance = instance.into();
        self
    }

    /// Present frames as `presentation` says.
    pub fn with_presentation(mut self, presentation: TestPresentation) -> Self {
        self.presentation = presentation;
        self
    }

    /// Run only where the host has every capability `requires` names.
    pub fn with_requires(mut self, requires: Vec<String>) -> Self {
        self.requires = requires;
        self
    }

    /// Move the clock by `frame_delta` seconds each frame.
    pub fn with_frame_delta(mut self, frame_delta: f32) -> Self {
        self.frame_delta = frame_delta;
        self
    }

    /// Run fixed ticks of `fixed_delta` seconds; `None` keeps the project's own.
    pub fn with_fixed_delta(mut self, fixed_delta: Option<f32>) -> Self {
        self.fixed_delta = fixed_delta;
        self
    }

    /// Fail the test after `max_frames` frames.
    pub fn with_max_frames(mut self, max_frames: u32) -> Self {
        self.max_frames = max_frames;
        self
    }

    /// Fail the test after `timeout_milliseconds`.
    pub fn with_timeout_milliseconds(mut self, timeout_milliseconds: u32) -> Self {
        self.timeout_milliseconds = timeout_milliseconds;
        self
    }

    /// Let the test have `max_instances` games started and not stopped at one time.
    pub fn with_max_instances(mut self, max_instances: u32) -> Self {
        self.max_instances = max_instances;
        self
    }

    /// Tag the test with `tags`, which a run selects by.
    pub fn with_tags(mut self, tags: Vec<String>) -> Self {
        self.tags = tags;
        self
    }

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
        if self.max_frames == 0 || self.timeout_milliseconds == 0 {
            return Err(TestOptionsError::ZeroBudget {
                max_frames: self.max_frames,
                timeout_milliseconds: self.timeout_milliseconds,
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
