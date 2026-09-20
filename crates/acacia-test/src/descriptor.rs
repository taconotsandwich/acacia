use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    pub fn validate(&self) -> Result<(), String> {
        for (name, delta) in [
            ("frame_delta_secs", Some(self.frame_delta_secs)),
            ("fixed_delta_secs", self.fixed_delta_secs),
        ] {
            if let Some(delta) = delta {
                if !delta.is_finite() || !(1.0e-5..=0.1).contains(&delta) {
                    return Err(format!(
                        "{name} must be finite and between 0.00001 and 0.1 seconds"
                    ));
                }
            }
        }
        if self.max_frames == 0 || self.timeout_ms == 0 {
            return Err("max_frames and timeout_ms must be greater than zero".to_owned());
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
    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err("a test requires a nonempty id and name".to_owned());
        }
        self.options
            .validate()
            .map_err(|error| format!("{}: {error}", self.id))
    }
}
