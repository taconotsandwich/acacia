use acacia_editor_host::notifications::{AUTO_DISMISS, EditorNotification, NotificationKind, NotificationQueue};
use acacia_ui_api::{UiActionId, UiActionPayloadData, UiDocumentInstanceId};
use acacia_ui_script::{UICollectionRow, UICollectionRows, UiActionEvent, UiPresentationCommands};

#[derive(Clone, Default)]
pub struct Notifications {
    queue: NotificationQueue,
    deadlines: Vec<(i32, f64)>,
    unread: usize,
    dirty: bool,
}

impl Notifications {
    pub fn clear_unread(&mut self) {
        if self.unread > 0 {
            self.unread = 0;
            self.dirty = true;
        }
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }
    pub fn report(&mut self, now: f64, result: Result<(), crate::actions::ShellActionError>) {
        if let Err(error) = result {
            self.update(
                now,
                vec![EditorNotification {
                    kind: NotificationKind::Error,
                    message: error.to_string(),
                }],
            );
        }
    }

    pub fn update(&mut self, now: f64, incoming: Vec<EditorNotification>) -> bool {
        let mut changed = false;
        for notification in incoming {
            let id = self.queue.push(notification.kind, notification.message);
            self.deadlines.push((id, now + AUTO_DISMISS.as_secs_f64()));
            self.unread += 1;
            changed = true;
        }
        self.deadlines.retain(|(id, deadline)| {
            if now >= *deadline {
                self.queue.dismiss(*id);
                changed = true;
                false
            } else {
                true
            }
        });
        changed
    }

    /// Seconds from `now` until the next message dismisses itself.
    pub fn next_expiry(&self, now: f64) -> Option<f64> {
        self.deadlines
            .iter()
            .map(|(_, deadline)| (deadline - now).max(0.0))
            .reduce(f64::min)
    }

    pub fn handle(&mut self, event: &UiActionEvent) -> bool {
        let Some(UiActionPayloadData::Command(command)) = event.payload() else {
            return false;
        };
        if command.action != UiActionId::from_name("--dismiss-notification") {
            return false;
        }
        if let Some(id) = event.item_text_key().and_then(|key| key.parse().ok()) {
            self.queue.dismiss(id);
            self.deadlines.retain(|(known, _)| *known != id);
        }
        true
    }

    pub fn publish(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        rows: &mut UICollectionRows,
    ) {
        crate::presentation::flag(commands, document, "has-unread-notifications", self.unread > 0);
        crate::presentation::text(
            commands,
            document,
            "unread-notification-count",
            &self.unread.to_string(),
        );
        rows.publish(
            commands,
            document,
            "notifications",
            self.queue
                .entries()
                .iter()
                .map(|entry| {
                    UICollectionRow::new(entry.id.to_string())
                        .text("message", &entry.text)
                        .text("severity", entry.kind.as_str())
                })
                .collect(),
        );
    }
}
