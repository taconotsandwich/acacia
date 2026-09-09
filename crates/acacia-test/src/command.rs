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
    Ui {
        canvas: String,
        element: String,
        action: UiTestAction,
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
    },
    Release {
        key: String,
    },
    TypeText {
        text: String,
    },
    MovePointer {
        x: f32,
        y: f32,
    },
    PressMouse {
        button: String,
    },
    ReleaseMouse {
        button: String,
    },
    Scroll {
        x: f32,
        y: f32,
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
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiTestAction {
    Click,
    ExpectText { value: String },
    ExpectVisible { value: bool },
    ExpectEnabled { value: bool },
    ExpectChecked { value: bool },
}
