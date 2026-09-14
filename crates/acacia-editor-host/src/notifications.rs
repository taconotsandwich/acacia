use acacia_editor::session::{EditorCommandResult, EditorCommandStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationKind {
    Info,
    Warn,
    Error,
}

impl NotificationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Debug)]
pub struct EditorNotification {
    pub kind: NotificationKind,
    pub message: String,
}

impl EditorNotification {
    pub fn world_saved(result: &EditorCommandResult) -> Self {
        if result.status == EditorCommandStatus::Failed {
            Self {
                kind: NotificationKind::Error,
                message: format!("Save failed: {}", result.message),
            }
        } else {
            Self {
                kind: NotificationKind::Info,
                message: "World saved".into(),
            }
        }
    }
}
