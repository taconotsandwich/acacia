use std::collections::{HashMap, HashSet};

use super::command_state::{CommandHistory, EditorCommand};
use super::{AssetEntry, EditorState};
use crate::EditorTransactionId;

/// What an asset refresh the user did not make replaced: the paths of the
/// rows it added, removed or rewrote, and whether the recorded asset file
/// operations can still replay from the project's import generation.
struct AssetRefresh {
    changed_paths: HashSet<String>,
    replays_stranded: bool,
}

impl AssetRefresh {
    fn between(before: &[AssetEntry], after: &[AssetEntry], replays_stranded: bool) -> Self {
        let (before_rows, after_rows) = (rows(before), rows(after));
        let changed_paths = before
            .iter()
            .filter(|asset| after_rows.get(asset.id.as_str()) != Some(asset))
            .chain(
                after
                    .iter()
                    .filter(|asset| before_rows.get(asset.id.as_str()) != Some(asset)),
            )
            .map(|asset| asset.path.clone())
            .collect();
        Self {
            changed_paths,
            replays_stranded,
        }
    }
}

fn rows(assets: &[AssetEntry]) -> HashMap<&str, &AssetEntry> {
    assets
        .iter()
        .map(|asset| (asset.id.as_str(), asset))
        .collect()
}

impl EditorCommand {
    /// Whether undoing or redoing this step would put back what `refresh`
    /// replaced. An asset step restores every row and replays its file
    /// operations from the import generation it left, so a replaced row or a
    /// stranded replay makes it stale. A tag rename restores the node asset
    /// sources it read, so it goes once one of those sources changed. A group
    /// goes whole, since it undoes as one step. Every other step restores
    /// state an asset refresh does not touch.
    fn restores_replaced(&self, refresh: &AssetRefresh) -> bool {
        match self {
            Self::Assets { .. } => refresh.replays_stranded || !refresh.changed_paths.is_empty(),
            Self::TagRename {
                sources_before,
                sources_after,
                ..
            } => sources_before
                .keys()
                .chain(sources_after.keys())
                .any(|path| refresh.changed_paths.contains(path)),
            Self::Group { commands, .. } => commands
                .iter()
                .any(|command| command.restores_replaced(refresh)),
            Self::Selection { .. }
            | Self::Tool { .. }
            | Self::World { .. }
            | Self::Settings { .. } => false,
        }
    }
}

impl CommandHistory {
    /// Drop the steps `stale` names from both stacks. What the open scopes
    /// recorded will undo as one step, so one stale edit there drops them all.
    fn forget_stale(&mut self, stale: impl Fn(&EditorCommand) -> bool) {
        self.undo_stack.retain(|command| !stale(command));
        self.redo_stack.retain(|command| !stale(command));
        if self.scopes.recorded_commands().any(&stale) {
            self.scopes.forget_recorded();
        }
    }
}

impl EditorState {
    /// Install asset rows a refresh the user did not ask for produced: a
    /// script build, a background import, a watcher rescan or a package
    /// refresh. Only the undo steps that would put back what it replaced go;
    /// the rest of the history stays. `replays_stranded` says the project's
    /// import generation is no longer the one the recorded asset file
    /// operations left, so none of them can replay.
    pub(crate) fn set_refreshed_assets(&mut self, assets: Vec<AssetEntry>, replays_stranded: bool) {
        let refresh = AssetRefresh::between(&self.assets, &assets, replays_stranded);
        self.history
            .forget_stale(|command| command.restores_replaced(&refresh));
        self.install_assets(assets);
    }

    /// The transactions the history can still undo or redo, with those the
    /// open scopes recorded: the ones a recorded file operation can still
    /// replay for.
    pub(crate) fn history_transaction_ids(&self) -> HashSet<EditorTransactionId> {
        let history = &self.history;
        history
            .undo_stack
            .iter()
            .chain(&history.redo_stack)
            .chain(history.scopes.recorded_commands())
            .flat_map(EditorCommand::transaction_ids)
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/state/refreshed_assets.rs"]
mod tests;
