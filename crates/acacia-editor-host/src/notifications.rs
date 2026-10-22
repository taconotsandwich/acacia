use acacia_editor::session::{EditorCommandResult, EditorCommandStatus};

pub const AUTO_DISMISS: std::time::Duration = std::time::Duration::from_secs(4);

#[derive(Clone)]
pub struct NotificationRecord {
    pub id: i32,
    pub text: String,
    pub kind: NotificationKind,
}

#[derive(Clone, Default)]
pub struct NotificationQueue {
    next_id: i32,
    entries: Vec<NotificationRecord>,
}

impl NotificationQueue {
    pub fn entries(&self) -> &[NotificationRecord] {
        &self.entries
    }

    pub fn push(&mut self, kind: NotificationKind, text: String) -> i32 {
        let id = self.next_id;
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("notification IDs exhausted");
        self.entries.push(NotificationRecord { id, text, kind });
        id
    }

    pub fn dismiss(&mut self, id: i32) {
        self.entries.retain(|entry| entry.id != id);
    }

    pub fn clear(&mut self) {
        // Timers may still hold old IDs after the visible queue is cleared.
        self.entries.clear();
    }
}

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

#[cfg(test)]
#[path = "tests/notifications.rs"]
mod tests;
