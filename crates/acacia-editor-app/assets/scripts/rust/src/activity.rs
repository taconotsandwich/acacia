use acacia_editor::presentation::activity::{debugger_rows, task_rows};
use acacia_editor::session::EditorJobId;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::{SESSION_THREAD_CLOSED, SessionHandle};
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, arena_str};
use acacia_ui::script::{UiCollectionRow, UiCollectionRows, UiPresentationSnapshot};
use acacia_ui_api::{
    UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase,
    UiLengthPercentage, UiPropertyId, UiPropertyValue, UiPropertyValueData, UiValueData,
};
use std::collections::BTreeMap;

use crate::collection_elements::{CollectionElements, SetStyle};
use crate::elements::Elements;
use crate::presentation::{flag, text};

mod follow;

#[derive(Clone, Default)]
pub struct Activity {
    command: String,
    clear_command: bool,
    follow: follow::LogFollow,
    /// Each task row's progress fill.
    fills: CollectionElements,
    /// Whether the Log tab was showing when last presented.
    shown: bool,
}

impl Activity {
    pub fn observe(&mut self, snapshot: &UiPresentationSnapshot, elements: &Elements) -> bool {
        self.follow.observe(snapshot, elements)
    }

    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.fills.poll(snapshot)
    }

    /// Forgets the elements of a document that was replaced.
    pub fn clear(&mut self, commands: &mut UiPresentationCommands) {
        self.fills.clear(commands);
        self.shown = false;
    }

    /// Gives the command field the keyboard as the Log tab comes into view,
    /// as Slint's field takes focus when the tab builds it.
    pub fn reveal(
        &mut self,
        commands: &mut UiPresentationCommands,
        shown: bool,
        elements: &Elements,
    ) {
        if !shown {
            self.shown = false;
        } else if !self.shown
            && let Some(input) = elements.get("console-command")
        {
            commands.focus(input);
            self.shown = true;
        }
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if id == "console-command" {
            match event.what() {
                (UiEventId::Change, UiEventPhase::End)
                    if event.changed() == Some(UiPropertyId::TEXT) =>
                {
                    self.command = event.text()?.to_owned();
                }
                (UiEventId::Submit, UiEventPhase::End) => {
                    let input = std::mem::take(&mut self.command);
                    self.clear_command = true;
                    return Some(
                        session
                            .with_services(move |services| services.submit_console_command(&input))
                            .ok_or_else(|| SESSION_THREAD_CLOSED.to_owned()),
                    );
                }
                (UiEventId::Submit, UiEventPhase::Cancel) => {
                    self.command.clear();
                    self.clear_command = true;
                }
                _ => return None,
            }
            return Some(Ok(()));
        }
        if id == "logs" {
            if event.what() == (UiEventId::Scroll, UiEventPhase::Update) {
                self.follow.scrolled();
                return Some(Ok(()));
            }
            if matches!(
                event.changed(),
                Some(UiPropertyId::SELECTED_INDEX | UiPropertyId::SELECTED_KEYS)
            ) && let Some(keys) = event.keys()
            {
                let index = keys
                    .first()
                    .and_then(|key| arena_str(event.arena(), key.text))?
                    .parse::<i32>()
                    .ok()?;
                return Some(
                    session
                        .with_session(move |session| session.log_view().select(index))
                        .ok_or_else(|| SESSION_THREAD_CLOSED.to_owned()),
                );
            }
        }
        if matches!(id, "log-info" | "log-warn" | "log-error" | "log-collapse")
            && let Some(UiActionPayloadData::Value(value)) = event.payload()
        {
            let UiValueData::Boolean(value) = value.data().ok()? else {
                return None;
            };
            let value = value.get();
            let id = id.to_owned();
            return Some(
                session
                    .with_session(move |session| {
                        let mut options = session.snapshot().log_panel.options;
                        match id.as_str() {
                            "log-info" => options.show_info = value,
                            "log-warn" => options.show_warn = value,
                            "log-error" => options.show_error = value,
                            "log-collapse" => options.collapse_duplicates = value,
                            _ => unreachable!(),
                        }
                        session.log_view_mut().set_options(options);
                    })
                    .ok_or_else(|| SESSION_THREAD_CLOSED.to_owned()),
            );
        }
        if event.what() != (UiEventId::Command, UiEventPhase::End) {
            return None;
        }
        match id {
            "input-trace-pause" => Some(
                session
                    .with_session(|session| {
                        session.set_play_input_trace_paused(!session.play_input_trace_paused());
                    })
                    .ok_or_else(|| SESSION_THREAD_CLOSED.to_owned()),
            ),
            "log-clear" => Some(
                session
                    .command(|session| session.clear_console())
                    .ok_or_else(|| SESSION_THREAD_CLOSED.to_owned())
                    .and_then(crate::actions::result),
            ),
            "log-help" => Some(
                session
                    .with_services(|services| services.submit_console_command("help"))
                    .ok_or_else(|| SESSION_THREAD_CLOSED.to_owned()),
            ),
            "tasks-clear" => Some(
                session
                    .command(|session| session.clear_finished_jobs())
                    .ok_or_else(|| SESSION_THREAD_CLOSED.to_owned())
                    .and_then(crate::actions::result),
            ),
            "task-cancel" => {
                let job = event.item_text_key()?.parse::<u64>().ok()?;
                Some(
                    session
                        .with_services(move |services| {
                            services.background().cancel_job(
                                &mut services.session().borrow_mut(),
                                EditorJobId::from_u64(job),
                            );
                        })
                        .ok_or_else(|| SESSION_THREAD_CLOSED.to_owned()),
                )
            }
            _ => None,
        }
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UiCollectionRows,
        elements: &Elements,
    ) {
        let panel = &snapshot.log_panel;
        self.follow.publish(panel.rows.len(), commands, elements);
        let options = panel.options;
        for (name, value) in [
            ("log-info", options.show_info),
            ("log-warn", options.show_warn),
            ("log-error", options.show_error),
            ("log-collapse", options.collapse_duplicates),
        ] {
            flag(commands, document, name, value);
        }
        collections.publish(
            commands,
            document,
            "logs",
            panel
                .rows
                .iter()
                .map(|row| {
                    UiCollectionRow::new(row.index.to_string())
                        .text("summary", &row.summary)
                        .text("source", &row.source)
                        .text("class", &row.level)
                })
                .collect(),
        );
        if let Some(logs) = elements.get("logs") {
            let selected = panel
                .selected
                .as_ref()
                .map(|row| commands.text_key(&row.index.to_string()));
            commands.set_selected_key(logs, selected);
        }
        let selected = panel.selected.as_ref();
        for (name, value) in [
            (
                "log-selected-level",
                selected.map_or("No log selected", |row| row.level.as_str()),
            ),
            (
                "log-selected-class",
                selected.map_or("", |row| row.level.as_str()),
            ),
            (
                "log-selected-summary",
                selected.map_or("", |row| row.summary.as_str()),
            ),
            (
                "log-selected-source",
                selected.map_or("", |row| row.source.as_str()),
            ),
            (
                "log-selected-detail",
                selected.map_or("", |row| row.detail.as_str()),
            ),
        ] {
            text(commands, document, name, value);
        }
        if self.clear_command
            && let Some(input) = elements.get("console-command")
        {
            commands.set_text(input, "");
            self.clear_command = false;
        }
        let play =
            acacia_editor::presentation::play::play_chrome_state(snapshot.play_session_state);
        text(
            commands,
            document,
            "debugger-session",
            &if play.label == "Stopped" {
                "No active play session".to_owned()
            } else {
                format!("Play session: {}", play.label)
            },
        );
        let tasks = task_rows(snapshot);
        flag(commands, document, "has-tasks", !tasks.is_empty());
        flag(commands, document, "no-tasks", tasks.is_empty());
        // A running task fills its share of the track; any other leaves it
        // empty.
        let progress: BTreeMap<String, f32> = tasks
            .iter()
            .map(|row| {
                let share = if row.is_running {
                    row.progress.clamp(0, 100) as f32
                } else {
                    0.0
                };
                (row.id.to_string(), share)
            })
            .collect();
        collections.publish(
            commands,
            document,
            "tasks",
            tasks
                .into_iter()
                .map(|row| {
                    UiCollectionRow::new(row.id.to_string())
                        .text("label", row.label)
                        .text("class", row.status)
                        .text("message", row.message)
                        .flag("running", row.is_running)
                })
                .collect(),
        );
        if let Some(view) = elements.get("tasks") {
            for key in progress.keys() {
                self.fills
                    .request(commands, view, key.clone(), key, "task-fill", false);
            }
        }
        self.fills.retain(commands, |key, fill, commands| {
            let Some(share) = progress.get(key) else {
                return false;
            };
            commands.set(
                fill,
                acacia_ui_style::longhand_id("width").unwrap(),
                UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
                    UiLengthPercentage::percent(*share),
                )),
            );
            true
        });
        use acacia_editor::presentation::activity::{
            input_debugger_rows, input_debugger_status, input_trace_rows,
        };
        text(
            commands,
            document,
            "input-debugger-status",
            &input_debugger_status(snapshot),
        );
        text(
            commands,
            document,
            "input-trace-pause-label",
            if snapshot.play_input_trace_paused {
                "Resume trace"
            } else {
                "Pause trace"
            },
        );
        for (collection, rows) in [
            ("input-debugger", input_debugger_rows(snapshot)),
            ("input-trace", input_trace_rows(snapshot)),
        ] {
            collections.publish(
                commands,
                document,
                collection,
                rows.into_iter()
                    .enumerate()
                    .map(|(index, row)| {
                        UiCollectionRow::new(index.to_string())
                            .text("scope", row.section)
                            .text("label", row.label)
                            .text("value", row.value)
                            .text("detail", row.detail)
                            .text("class", row.severity)
                    })
                    .collect(),
            );
        }
        let debugger = debugger_rows(snapshot);
        flag(commands, document, "has-debugger", !debugger.is_empty());
        flag(commands, document, "no-debugger", debugger.is_empty());
        collections.publish(
            commands,
            document,
            "debugger",
            debugger
                .into_iter()
                .enumerate()
                .map(|(index, row)| {
                    UiCollectionRow::new(index.to_string())
                        .text("scope", row.section)
                        .text("label", row.label)
                        .text("value", row.value)
                        .text("detail", row.detail)
                        .text("class", row.severity)
                })
                .collect(),
        );
    }
}
