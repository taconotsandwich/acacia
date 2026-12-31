use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum TestCommand {
    CaptureFrame {
        name: String,
        #[serde(default)]
        compare: Option<crate::ImageTolerance>,
        #[serde(default)]
        source: Option<crate::SourceLocation>,
    },
    #[serde(rename = "ui")]
    UI {
        target: crate::UITestTarget,
        action: UITestAction,
        #[serde(default)]
        source: Option<crate::SourceLocation>,
    },
    MatchSnapshot {
        name: String,
        value: Value,
        #[serde(default)]
        tolerance: crate::SnapshotTolerance,
        #[serde(default)]
        source: Option<crate::SourceLocation>,
    },
    Press {
        key: String,
        #[serde(default)]
        window: u64,
    },
    Release {
        key: String,
        #[serde(default)]
        window: u64,
    },
    TypeText {
        text: String,
        #[serde(default)]
        window: u64,
    },
    MovePointer {
        x: f32,
        y: f32,
        #[serde(default)]
        window: u64,
    },
    PressMouse {
        button: String,
        #[serde(default)]
        window: u64,
    },
    ReleaseMouse {
        button: String,
        #[serde(default)]
        window: u64,
    },
    Scroll {
        x: f32,
        y: f32,
        #[serde(default)]
        window: u64,
    },
    Window {
        window: crate::TestWindow,
        action: crate::WindowTestAction,
        #[serde(default)]
        source: Option<crate::SourceLocation>,
    },
    SetGamepadButton {
        device: u32,
        button: u32,
        pressed: bool,
    },
    SetGamepadAxis {
        device: u32,
        axis: u32,
        value: f32,
    },
    ReleaseAll,

    ExpectLog {
        message: String,
        count: u32,
    },
    Observe {
        name: String,
        value: Value,
    },
    AttachText {
        name: String,
        text: String,
    },
    AttachFile {
        name: String,
        path: String,
    },
    BeginMeasure {
        name: String,
        #[serde(default)]
        options: crate::MeasureOptions,
        #[serde(default)]
        budget: Option<crate::MeasureBudget>,
        #[serde(default)]
        source: Option<crate::SourceLocation>,
    },
    EndMeasure {
        name: String,
        #[serde(default)]
        managed_allocated_bytes: Option<u64>,
    },
    /// Start a game beside the test's own. The runner does it before the next
    /// frame.
    SpawnInstance {
        spec: crate::TestInstanceSpec,
        #[serde(default)]
        source: Option<crate::SourceLocation>,
    },
    /// End the game `name` and wait until it is gone. The runner does it
    /// before the next frame.
    StopInstance {
        name: String,
    },
    /// Wait until the game `name` has published the launch value `key`, for
    /// `timeout_ms` at most. No frame runs until then.
    AwaitLaunchValue {
        name: String,
        key: String,
        timeout_ms: u64,
        #[serde(default)]
        source: Option<crate::SourceLocation>,
    },
}

impl TestCommand {
    /// Whether the runner carries this command out, and not the host of the
    /// test.
    pub fn is_for_runner(&self) -> bool {
        matches!(
            self,
            Self::SpawnInstance { .. } | Self::StopInstance { .. } | Self::AwaitLaunchValue { .. }
        )
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UITestAction {
    Click,
    PointerDown,
    PointerUp,
    MovePointer,
    TypeText { text: String },
    Key { key: String, pressed: bool },
    Scroll { x: f32, y: f32 },
    ExpectText { value: String },
    ExpectVisible { value: bool },
    ExpectEnabled { value: bool },
    ExpectChecked { value: bool },
}
