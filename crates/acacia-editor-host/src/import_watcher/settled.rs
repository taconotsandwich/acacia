use std::path::Path;

use acacia_import::WatchBatch;
use acacia_import::watch_notify::{Event, EventKind, event::ModifyKind, event::RenameMode};
use acacia_project::ignore::{ACACIA_IGNORE_FILE, ProjectIgnore};

use super::events::{EventState, is_ignored_path};

#[derive(Default)]
pub(super) struct SettledChanges {
    pub(super) paths: Vec<(String, EventState)>,
    pub(super) rescan: bool,
    pub(super) ignore_changed: bool,
    pub(super) errors: Vec<String>,
}

pub(super) fn settled_changes(root: &Path, ignore: &ProjectIgnore, batches: Vec<WatchBatch>) -> SettledChanges {
    let mut changes = SettledChanges::default();
    for batch in batches {
        match batch {
            Ok(batch) => {
                for event in batch {
                    changes.absorb(root, ignore, event.event);
                }
            }
            Err(errors) => {
                changes.rescan = true;
                changes.errors.extend(errors.into_iter().map(|error| error.to_string()));
            }
        }
    }
    changes
}

impl SettledChanges {
    fn absorb(&mut self, root: &Path, ignore: &ProjectIgnore, event: Event) {
        self.rescan |= event.need_rescan();
        let state = match event.kind {
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => EventState::Removed,
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
                if let [from, to] = event.paths.as_slice() {
                    self.note(root, ignore, from, EventState::Removed);
                    self.note(root, ignore, to, EventState::Present);
                } else {
                    self.rescan = true;
                }
                return;
            }
            EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(RenameMode::To)) => EventState::Present,
            EventKind::Modify(ModifyKind::Name(_)) | EventKind::Any | EventKind::Other => {
                self.rescan |= event.paths.is_empty();
                for path in event.paths {
                    if self.relative_asset_path(root, ignore, &path, path.is_dir()).is_some() {
                        self.rescan = true;
                    }
                }
                return;
            }
            EventKind::Modify(_) => EventState::Present,
            EventKind::Access(_) => return,
        };
        for path in event.paths {
            self.note(root, ignore, &path, state);
        }
    }

    fn relative_asset_path(
        &mut self,
        root: &Path,
        ignore: &ProjectIgnore,
        path: &Path,
        is_dir: bool,
    ) -> Option<String> {
        let relative = path.strip_prefix(root).ok()?;
        let Some(relative) = relative.to_str() else {
            self.rescan = true;
            self.errors.push(format!("Unsupported non-UTF-8 asset path: {path:?}"));
            return None;
        };
        #[cfg(not(windows))]
        if relative.contains('\\') {
            self.rescan = true;
            self.errors.push(format!(
                "Asset path {path:?} contains a backslash, which is not canonical on this platform"
            ));
            return None;
        }
        #[cfg(windows)]
        let relative = relative.replace('\\', "/");
        if relative.is_empty() {
            self.rescan = true;
            return Some("assets".to_string());
        }
        let relative = format!("assets/{relative}");
        if relative.rsplit('/').next() == Some(ACACIA_IGNORE_FILE) {
            self.ignore_changed = true;
            return None;
        }
        (!is_ignored_path(&relative) && !ignore.is_ignored_relative(&relative, is_dir)).then_some(relative)
    }

    fn note(&mut self, root: &Path, ignore: &ProjectIgnore, path: &Path, state: EventState) {
        let is_dir = state == EventState::Present && path.is_dir();
        let Some(relative) = self.relative_asset_path(root, ignore, path, is_dir) else {
            return;
        };
        if is_dir {
            self.rescan = true;
            return;
        }
        self.paths.push((relative, state));
    }
}

#[cfg(test)]
#[path = "../tests/import_watcher/settled/mod.rs"]
mod tests;
