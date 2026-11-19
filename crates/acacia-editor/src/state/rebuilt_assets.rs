use std::collections::{HashMap, HashSet};

use super::command_state::{CommandHistory, EditorCommand};
use super::{AssetEntry, EditorState};

/// What a script build replaced when it re-derived the asset rows: the paths
/// of the rows it added, removed or rewrote, and whether it published a new
/// import generation.
struct AssetRefresh {
    changed_paths: HashSet<String>,
    generation_moved: bool,
}

impl AssetRefresh {
    fn between(before: &[AssetEntry], after: &[AssetEntry], generation_moved: bool) -> Self {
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
            generation_moved,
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
    /// new generation strands it. A tag rename restores the node asset sources
    /// it read, so it goes once one of those sources changed. A group goes
    /// whole, since it undoes as one step. Every other step restores state an
    /// asset refresh does not touch.
    fn restores_replaced(&self, refresh: &AssetRefresh) -> bool {
        match self {
            Self::Assets { .. } => refresh.generation_moved || !refresh.changed_paths.is_empty(),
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
        if self
            .scopes
            .recorded_commands_mut()
            .any(|command| stale(command))
        {
            self.scopes.forget_recorded();
        }
    }
}

impl EditorState {
    /// Install the asset rows a script build left. The build rewrites data
    /// asset schemas and reimports managed importer sources without an edit of
    /// the user's, so only the undo steps that would put back what it replaced
    /// go; the rest of the history stays. `generation_moved` says the build
    /// published a new import generation.
    pub(crate) fn set_rebuilt_assets(&mut self, assets: Vec<AssetEntry>, generation_moved: bool) {
        let refresh = AssetRefresh::between(&self.assets, &assets, generation_moved);
        self.history
            .forget_stale(|command| command.restores_replaced(&refresh));
        self.set_assets_preserving_history(assets);
    }
}

#[cfg(test)]
#[path = "../tests/state/rebuilt_assets.rs"]
mod tests;
