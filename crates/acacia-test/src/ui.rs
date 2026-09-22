use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum TestWindow {
    Id(u64),
    Title(String),
}

impl From<u64> for TestWindow {
    fn from(id: u64) -> Self {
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
pub enum UiTestCanvas {
    Fixture { canvas: String },
    Window { window: TestWindow },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum UiTestKey {
    Text(String),
    Integer(i64),
}

impl From<&str> for UiTestKey {
    fn from(key: &str) -> Self {
        Self::Text(key.into())
    }
}
impl From<String> for UiTestKey {
    fn from(key: String) -> Self {
        Self::Text(key)
    }
}
impl From<i64> for UiTestKey {
    fn from(key: i64) -> Self {
        Self::Integer(key)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct UiTestItem {
    pub key: UiTestKey,
    pub element: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct UiTestTarget {
    #[serde(flatten)]
    pub canvas: UiTestCanvas,
    pub element: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<UiTestItem>,
}

impl UiTestTarget {
    pub fn fixture(canvas: impl Into<String>, element: impl Into<String>) -> Self {
        Self {
            canvas: UiTestCanvas::Fixture {
                canvas: canvas.into(),
            },
            element: element.into(),
            item: None,
        }
    }
    pub fn window(window: impl Into<TestWindow>, element: impl Into<String>) -> Self {
        Self {
            canvas: UiTestCanvas::Window {
                window: window.into(),
            },
            element: element.into(),
            item: None,
        }
    }
}
