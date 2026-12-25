use super::{LogOptions, LogRow, log_row, selected_log_index, visible_log_entries};
use crate::state::{ConsoleEntry, EditorDiagnostic, EditorPanelSnapshot, Revised};
use std::cell::{Cell, RefCell};

impl Default for LogOptions {
    fn default() -> Self {
        Self {
            show_info: true,
            show_warn: true,
            show_error: true,
            collapse_duplicates: false,
        }
    }
}

/// Whose entries the Console shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LogGame {
    #[default]
    All,
    /// The entries of the editor itself, which no game wrote.
    Editor,
    /// The entries of the game of this name.
    Named(String),
}

impl LogGame {
    pub(super) fn shows(&self, entry: &ConsoleEntry) -> bool {
        match self {
            Self::All => true,
            Self::Editor => entry.instance.is_none(),
            Self::Named(name) => entry.instance.as_ref() == Some(name),
        }
    }
}

/// The games the Console tells apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogGames {
    /// The games it holds entries of, in the order they first wrote one, and
    /// after them the shown game when it has yet to write.
    pub names: Vec<String>,
    pub shown: LogGame,
}

#[derive(Debug)]
pub struct LogView {
    options: LogOptions,
    /// Whose entries the user chose to see. It outlives the entries of its
    /// game until a Play starts without that game.
    game: RefCell<LogGame>,
    /// Whether Play has had more than one game since the Console was cleared.
    several_games: Cell<bool>,
    selected: Cell<i32>,
    /// The last panel, handed out again while nothing it shows changes.
    last: RefCell<Option<ProjectedPanel>>,
}

/// A panel with what it was made from, as far as the panel does not say so
/// itself.
#[derive(Debug)]
struct ProjectedPanel {
    entries_revision: u64,
    diagnostics: Vec<EditorDiagnostic>,
    panel: LogPanel,
}

impl Default for LogView {
    fn default() -> Self {
        Self {
            options: LogOptions::default(),
            game: RefCell::default(),
            several_games: Cell::new(false),
            selected: Cell::new(-1),
            last: RefCell::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct LogPanel {
    pub options: LogOptions,
    /// The games the Console tells apart. `None` until Play has more than one
    /// game.
    pub games: Option<LogGames>,
    pub rows: Revised<Vec<LogRow>>,
    pub selected: Option<LogRow>,
}

impl LogView {
    pub fn select(&self, index: i32) {
        self.selected.set(index);
    }
    pub fn set_options(&mut self, options: LogOptions) {
        self.options = options;
    }
    /// Show the entries `game` names from now on.
    pub fn show_game(&mut self, game: LogGame) {
        self.game = RefCell::new(game);
    }

    /// Follow the Console as it is cleared. The options and the game to show
    /// stay chosen.
    pub(crate) fn console_cleared(&self) {
        self.selected.set(-1);
        self.several_games.set(false);
    }

    /// Follow the session to another project, whose games are others.
    pub(crate) fn project_replaced(&self) {
        self.console_cleared();
        self.game.take();
    }

    /// The games to tell apart, once Play has had more than one since the
    /// Console was cleared. All entries show while the chosen game has no entry
    /// and no part in the running Play. The choice is kept for the Play that
    /// starts that game again, and forgotten with one that does not.
    fn games(&self, snapshot: &EditorPanelSnapshot) -> Option<LogGames> {
        let playing = &snapshot.play_instances;
        let mut names = Vec::new();
        for name in snapshot
            .console_entries
            .iter()
            .filter_map(|entry| entry.instance.as_ref())
        {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        // Games of a Play that did not start may have written, and are not in
        // the list of those that play.
        if playing.len() > 1 || names.len() > 1 {
            self.several_games.set(true);
        }
        let mut chosen = self.game.borrow_mut();
        let mut shown = chosen.clone();
        if let LogGame::Named(name) = &*chosen
            && !names.contains(name)
        {
            if playing.iter().any(|game| game.name == *name) {
                names.push(name.clone());
            } else {
                shown = LogGame::All;
                if !playing.is_empty() {
                    *chosen = LogGame::All;
                }
            }
        }
        self.several_games.get().then_some(LogGames { names, shown })
    }

    /// Publishing resolves a missing/filtered selection to the last visible row.
    /// Remember that row so subsequent publications retain it as entries arrive.
    /// The published panel borrows nothing and can be read from other threads.
    pub fn project(&self, snapshot: &EditorPanelSnapshot) -> LogPanel {
        let games = self.games(snapshot);
        let entries_revision = snapshot.console_entries.revision();
        let mut last = self.last.borrow_mut();
        if let Some(last) = &*last
            && last.entries_revision == entries_revision
            && last.diagnostics == snapshot.diagnostics
            && last.panel.options == self.options
            && last.panel.games == games
            && last.panel.selected.as_ref().map_or(-1, |row| row.index) == self.selected.get()
        {
            return last.panel.clone();
        }
        let visible = visible_log_entries(snapshot, self.options, games.as_ref().map(|games| &games.shown));
        let selected = selected_log_index(&visible, self.selected.get());
        self.selected.set(selected);
        let rows = visible
            .iter()
            .map(|(index, entry)| log_row(*index, entry, *index as i32 == selected, games.is_some()))
            .collect::<Vec<_>>();
        let panel = LogPanel {
            options: self.options,
            games,
            selected: rows.iter().find(|row| row.selected).cloned(),
            rows: rows.into(),
        };
        *last = Some(ProjectedPanel {
            entries_revision,
            diagnostics: snapshot.diagnostics.clone(),
            panel: panel.clone(),
        });
        panel
    }
}

#[cfg(test)]
#[path = "../../tests/presentation/activity/log_view.rs"]
mod tests;
