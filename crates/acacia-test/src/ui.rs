use acacia_core::WindowId;
use serde::{Deserialize, Serialize};

/// The window a UI step acts on.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum TestWindow {
    /// The window with the id.
    #[serde(with = "window_id")]
    Id(WindowId),
    /// The window with the title.
    Title(String),
}

/// A window id as the number the wire carries.
mod window_id {
    use acacia_core::WindowId;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(id: &WindowId, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(id.value())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<WindowId, D::Error> {
        u64::deserialize(deserializer).map(acacia_core::engine::window_id_from_raw)
    }
}

impl From<WindowId> for TestWindow {
    fn from(id: WindowId) -> Self {
        Self::Id(id)
    }
}
impl From<&str> for TestWindow {
    fn from(title: &str) -> Self {
        Self::Title(title.into())
    }
}
impl From<String> for TestWindow {
    fn from(title: String) -> Self {
        Self::Title(title)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WindowTestAction {
    Focus { focused: bool },
    Resize { width: u32, height: u32 },
    Close,
    ExpectOpen { value: bool },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum UITestCanvas {
    Fixture { canvas: String },
    Window { window: TestWindow },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum UITestKey {
    Text(String),
    Integer(i64),
}

impl From<&str> for UITestKey {
    fn from(key: &str) -> Self {
        Self::Text(key.into())
    }
}
impl From<String> for UITestKey {
    fn from(key: String) -> Self {
        Self::Text(key)
    }
}
impl From<i64> for UITestKey {
    fn from(key: i64) -> Self {
        Self::Integer(key)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct UITestItem {
    pub key: UITestKey,
    pub element: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct UITestTarget {
    #[serde(flatten)]
    pub canvas: UITestCanvas,
    pub element: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<UITestItem>,
}

impl UITestTarget {
    pub fn fixture(canvas: impl Into<String>, element: impl Into<String>) -> Self {
        Self {
            canvas: UITestCanvas::Fixture { canvas: canvas.into() },
            element: element.into(),
            item: None,
        }
    }
    pub fn window(window: impl Into<TestWindow>, element: impl Into<String>) -> Self {
        Self {
            canvas: UITestCanvas::Window { window: window.into() },
            element: element.into(),
            item: None,
        }
    }
}
