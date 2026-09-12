use std::path::Path;

use acacia_import::watch_notify::{event::ModifyKind, event::RenameMode, Event, EventKind};
use acacia_import::WatchBatch;

use super::events::{is_ignored_path, EventState};

#[derive(Default)]
pub(super) struct SettledChanges {
    pub(super) paths: Vec<(String, EventState)>,
    pub(super) rescan: bool,
    pub(super) errors: Vec<String>,
}

pub(super) fn settled_changes(root: &Path, batches: Vec<WatchBatch>) -> SettledChanges {
    let mut changes = SettledChanges::default();
    for batch in batches {
        match batch {
            Ok(batch) => {
                for event in batch {
                    changes.absorb(root, event.event);
                }
            }
            Err(errors) => {
                changes.rescan = true;
                changes
                    .errors
                    .extend(errors.into_iter().map(|error| error.to_string()));
            }
        }
    }
    changes
}

impl SettledChanges {
    fn absorb(&mut self, root: &Path, event: Event) {
        self.rescan |= event.need_rescan();
        let state = match event.kind {
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
                EventState::Removed
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
                if let [from, to] = event.paths.as_slice() {
                    self.note(root, from, EventState::Removed);
                    self.note(root, to, EventState::Present);
                } else {
                    self.rescan = true;
                }
                return;
            }
            EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
                EventState::Present
            }
            EventKind::Modify(ModifyKind::Name(_)) | EventKind::Any | EventKind::Other => {
                self.rescan |= event.paths.is_empty();
                for path in event.paths {
                    if self.relative_asset_path(root, &path).is_some() {
                        self.rescan = true;
                    }
                }
                return;
            }
            EventKind::Modify(_) => EventState::Present,
            EventKind::Access(_) => return,
        };
        for path in event.paths {
            self.note(root, &path, state);
        }
    }

    fn relative_asset_path(&mut self, root: &Path, path: &Path) -> Option<String> {
        let relative = path.strip_prefix(root).ok()?;
        let Some(relative) = relative.to_str() else {
            self.rescan = true;
            self.errors
                .push(format!("Unsupported non-UTF-8 asset path: {path:?}"));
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
        let relative = if relative.is_empty() {
            self.rescan = true;
            "assets".to_string()
        } else {
            format!("assets/{relative}")
        };
        (!is_ignored_path(&relative)).then_some(relative)
    }

    fn note(&mut self, root: &Path, path: &Path, state: EventState) {
        let Some(relative) = self.relative_asset_path(root, path) else {
            return;
        };
        if state == EventState::Present && path.is_dir() {
            self.rescan = true;
            return;
        }
        self.paths.push((relative, state));
    }
}

#[cfg(test)]
#[path = "../../../tests/app/background_work/import_watcher/settled/mod.rs"]
mod tests;
