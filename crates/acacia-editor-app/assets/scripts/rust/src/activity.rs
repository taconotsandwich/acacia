use acacia_editor::presentation::activity::{LogGame, LogGames, debugger_rows, task_rows};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::{SESSION_THREAD_CLOSED, SessionHandle};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue, routes};
use acacia_ui_api::{UICollectionKey, UIEvent, UIPropertyId};
use acacia_ui_mount::dom::{Document, UICollectionRow, UICollectionRows};

use crate::presentation::{flag, text};
use crate::ui_event;

mod follow;

#[derive(Clone, Default)]
pub struct Activity {
    command: String,
    clear_command: bool,
    follow: follow::LogFollow,
    /// Whether the Log tab was showing when last presented.
    shown: bool,
}

/// Ask a run job to stop, as an agent does. The job board answers, so a session
/// thread busy with that very job holds nothing up.
fn cancel(session: &SessionHandle, job: &str) -> Result<(), crate::actions::ShellActionError> {
    let args = std::collections::BTreeMap::from([("jobId".to_owned(), job.into())]);
    let request = EditorHostRequest::new("run")
        .with_argument("operation", routes::api::EDITOR_SESSION_JOBS_CANCEL.into())
        .with_argument("args", EditorHostValue::Object(args));
    match session.dispatch(request).error {
        None => Ok(()),
        Some(error) => Err(crate::actions::ShellActionError::RouteRejected(error.message)),
    }
}

/// What the options of the Console's game field stand for. A game's key says
/// that it is one, so a game may have any name.
const ALL_GAMES: &str = "all";
const EDITOR_ENTRIES: &str = "editor";
const GAME_PREFIX: &str = "game:";

fn log_game(key: &str) -> Option<LogGame> {
    match key {
        ALL_GAMES => Some(LogGame::All),
        EDITOR_ENTRIES => Some(LogGame::Editor),
        _ => key
            .strip_prefix(GAME_PREFIX)
            .map(|name| LogGame::Named(name.to_owned())),
    }
}

fn log_game_key(game: &LogGame) -> String {
    match game {
        LogGame::All => ALL_GAMES.to_owned(),
        LogGame::Editor => EDITOR_ENTRIES.to_owned(),
        LogGame::Named(name) => format!("{GAME_PREFIX}{name}"),
    }
}

/// The options of the game field: all, the editor, and each game.
fn log_game_options(games: &LogGames) -> Vec<UICollectionRow> {
    let named = games
        .names
        .iter()
        .map(|name| (LogGame::Named(name.clone()), name.as_str()));
    [(LogGame::All, "All games"), (LogGame::Editor, "Editor")]
        .into_iter()
        .chain(named)
        .map(|(game, label)| UICollectionRow::new(log_game_key(&game)).text("label", label))
        .collect()
}

impl Activity {
    pub fn observe(&mut self, doc: &Document<'_>) -> bool {
        self.follow.observe(doc)
    }

    /// Forgets the elements of a document that was replaced.
    pub fn clear(&mut self) {
        self.shown = false;
    }

    /// Gives the command field the keyboard as the Log tab comes into view,
    /// as Slint's field takes focus when the tab builds it.
    pub fn reveal(&mut self, doc: &Document<'_>, shown: bool) {
        if !shown {
            self.shown = false;
        } else if !self.shown
            && let Some(input) = doc.get_element_by_id("console-command")
        {
            let _ = input.focus();
            self.shown = true;
        }
    }

    pub fn handle(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let id = event.authored_id();
        if id == "console-command" {
            match event.event_type() {
                "input" if event.subject() == UIPropertyId::TEXT.value() => {
                    self.command = ui_event::text(event)?.to_owned();
                }
                "submit" => {
                    let input = std::mem::take(&mut self.command);
                    self.clear_command = true;
                    return Some(
                        session
                            .with_services(move |services| services.submit_console_command(&input))
                            .ok_or_else(|| crate::actions::ShellActionError::refused(SESSION_THREAD_CLOSED)),
                    );
                }
                "cancel" => {
                    self.command.clear();
                    self.clear_command = true;
                }
                _ => return None,
            }
            return Some(Ok(()));
        }
        if id == "logs" {
            if event.event_type() == "scroll" {
                self.follow.scrolled();
                return Some(Ok(()));
            }
            if matches!(
                event.changed(),
                Some(UIPropertyId::SELECTED_INDEX | UIPropertyId::SELECTED_KEYS)
            ) && let Some(keys) = ui_event::keys(event)
            {
                let index = keys.first().and_then(|key| match key {
                    UICollectionKey::Text(text) => text.parse::<i32>().ok(),
                    _ => None,
                })?;
                return Some(
                    session
                        .with_session(move |session| session.log_view().select(index))
                        .ok_or_else(|| crate::actions::ShellActionError::refused(SESSION_THREAD_CLOSED)),
                );
            }
        }
        if id == "log-game"
            && event.changed() == Some(UIPropertyId::SELECTED_KEYS)
            && let Some(keys) = ui_event::keys(event)
        {
            let game = keys.first().and_then(|key| match key {
                UICollectionKey::Text(key) => log_game(key),
                _ => None,
            })?;
            return Some(
                session
                    .with_session(move |session| session.log_view_mut().show_game(game))
                    .ok_or_else(|| crate::actions::ShellActionError::refused(SESSION_THREAD_CLOSED)),
            );
        }
        if matches!(id, "log-info" | "log-warn" | "log-error" | "log-collapse")
            && let Some(value) = ui_event::boolean(event)
        {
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
                    .ok_or_else(|| crate::actions::ShellActionError::refused(SESSION_THREAD_CLOSED)),
            );
        }
        if event.event_type() != "command" {
            return None;
        }
        match id {
            "input-trace-pause" => Some(
                session
                    .with_session(|session| {
                        session.set_play_input_trace_paused(!session.play_input_trace_paused());
                    })
                    .ok_or_else(|| crate::actions::ShellActionError::refused(SESSION_THREAD_CLOSED)),
            ),
            "log-clear" => Some(
                session
                    .command(|session| session.clear_console())
                    .ok_or_else(|| crate::actions::ShellActionError::refused(SESSION_THREAD_CLOSED))
                    .and_then(crate::actions::result),
            ),
            "log-help" => Some(
                session
                    .with_services(|services| services.submit_console_command("help"))
                    .ok_or_else(|| crate::actions::ShellActionError::refused(SESSION_THREAD_CLOSED)),
            ),
            "tasks-clear" => Some(
                session
                    .command(|session| session.clear_finished_run_jobs())
                    .ok_or_else(|| crate::actions::ShellActionError::refused(SESSION_THREAD_CLOSED))
                    .and_then(crate::actions::result),
            ),
            "task-cancel" => {
                let job = ui_event::item_text_key(event)?;
                Some(cancel(session, job))
            }
            _ => None,
        }
    }

    pub fn publish(&mut self, doc: &Document<'_>, snapshot: &EditorPanelSnapshot, collections: &mut UICollectionRows) {
        let panel = &snapshot.log_panel;
        self.follow.publish(panel.rows.len(), doc);
        let options = panel.options;
        for (name, value) in [
            ("log-info", options.show_info),
            ("log-warn", options.show_warn),
            ("log-error", options.show_error),
            ("log-collapse", options.collapse_duplicates),
        ] {
            flag(doc, name, value);
        }
        collections.publish(
            doc,
            "logs",
            panel
                .rows
                .iter()
                .map(|row| {
                    UICollectionRow::new(row.index.to_string())
                        .text("summary", &row.summary)
                        .flag("named", !row.game.is_empty())
                        .text("game", &row.game)
                        .text("source", &row.source)
                        .text("class", &row.level)
                })
                .collect(),
        );
        if let Some(logs) = doc.get_element_by_id("logs") {
            let selected = panel
                .selected
                .as_ref()
                .map(|row| UICollectionKey::Text(row.index.to_string()));
            let _ = logs.set_selected_key(selected.as_ref());
        }
        flag(doc, "log-games", panel.games.is_some());
        if let Some(games) = &panel.games {
            collections.publish(doc, "log-game-options", log_game_options(games));
            if let Some(field) = doc.get_element_by_id("log-game") {
                let shown = UICollectionKey::Text(log_game_key(&games.shown));
                let _ = field.set_selected_key(Some(&shown));
            }
        }
        let selected = panel.selected.as_ref();
        flag(
            doc,
            "log-selected-named",
            selected.is_some_and(|row| !row.game.is_empty()),
        );
        for (name, value) in [
            (
                "log-selected-level",
                selected.map_or("No log selected", |row| row.level.as_str()),
            ),
            ("log-selected-class", selected.map_or("", |row| row.level.as_str())),
            ("log-selected-summary", selected.map_or("", |row| row.summary.as_str())),
            ("log-selected-game", selected.map_or("", |row| row.game.as_str())),
            ("log-selected-source", selected.map_or("", |row| row.source.as_str())),
            ("log-selected-detail", selected.map_or("", |row| row.detail.as_str())),
        ] {
            text(doc, name, value);
        }
        if self.clear_command
            && let Some(input) = doc.get_element_by_id("console-command")
        {
            let _ = input.set_value("");
            self.clear_command = false;
        }
        let play = acacia_editor::presentation::play::play_chrome_state(snapshot.play_session_state);
        text(
            doc,
            "debugger-session",
            &if play.label == "Stopped" {
                "No active play session".to_owned()
            } else {
                format!("Play session: {}", play.label)
            },
        );
        let tasks = task_rows(snapshot);
        flag(doc, "has-tasks", !tasks.is_empty());
        flag(doc, "no-tasks", tasks.is_empty());
        // A running task fills its share of the track; any other leaves it
        // empty.
        collections.publish(
            doc,
            "tasks",
            tasks
                .into_iter()
                .map(|row| {
                    let share = if row.is_running {
                        f64::from(row.progress.clamp(0, 100))
                    } else {
                        0.0
                    };
                    UICollectionRow::new(row.id)
                        .text("label", row.label)
                        .text("class", row.status)
                        .text("message", row.message)
                        .flag("running", row.is_running)
                        .number("progress", share)
                })
                .collect(),
        );
        use acacia_editor::presentation::activity::{input_debugger_rows, input_debugger_status, input_trace_rows};
        text(doc, "input-debugger-status", &input_debugger_status(snapshot));
        text(
            doc,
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
                doc,
                collection,
                rows.into_iter()
                    .enumerate()
                    .map(|(index, row)| {
                        UICollectionRow::new(index.to_string())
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
        flag(doc, "has-debugger", !debugger.is_empty());
        flag(doc, "no-debugger", debugger.is_empty());
        collections.publish(
            doc,
            "debugger",
            debugger
                .into_iter()
                .enumerate()
                .map(|(index, row)| {
                    UICollectionRow::new(index.to_string())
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
