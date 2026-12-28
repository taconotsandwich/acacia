use std::time::Instant;

use super::reconciliation::{record_known_path, scan_project};
use super::settled::settled_changes;
use super::*;

impl ImportWatcher {
    pub(super) fn retain_claimed_paths(&mut self) {
        if !self.pending_imports.has_pending() && self.held_retries.paths().next().is_none() {
            return;
        }
        let Ok(catalog) = self.import_service.catalog_snapshot() else {
            return;
        };
        let ignore = &self.project_ignore;
        let claimed = |path: &str| {
            !ignore.is_ignored_relative(path, false) && catalog.entry_for_source(std::path::Path::new(path)).is_some()
        };
        self.pending_imports.retain(claimed);
        self.held_retries.retain(claimed);
    }

    pub(super) fn drain_fs_events(&mut self, session: &mut EditorSession) -> (Vec<String>, bool) {
        let changes = settled_changes(&self.watch_root, &self.project_ignore, self.watcher.drain());
        let rescan = changes.rescan;
        if rescan {
            self.reconciliation.request();
        }
        if changes.ignore_changed {
            self.note_ignore_changed();
        }
        for error in changes.errors {
            self.report_watch_error(session, &error);
        }
        let observed = changes.paths.iter().map(|(path, _)| path.clone()).collect();
        self.absorb_paths(changes.paths);
        (observed, rescan)
    }

    fn absorb_paths(&mut self, paths: Vec<(String, EventState)>) {
        let mut observed_paths = BTreeSet::new();
        let mut direct_targets = BTreeSet::new();
        for (path, state) in paths {
            record_known_path(&mut self.known_paths, &path, state);
            observed_paths.insert(path.clone());
            apply_direct_import_event(
                &mut self.pending_imports,
                &mut self.held_retries,
                &mut self.in_flight,
                &mut direct_targets,
                &path,
                state,
                &self.importable_exts,
            );
        }
        for target in direct_targets {
            self.pending_imports.note(target);
        }
        self.retain_claimed_paths();
        let pending_targets = self.pending_imports.pending_paths();
        self.deferred_dependency_events.note_later_targets(&pending_targets);
        if self.in_flight.is_some() || self.dependency_index_retry_in_flight || self.pending_imports.has_pending() {
            self.deferred_dependency_events
                .defer_paths(observed_paths, &pending_targets, &self.dependency_index);
            return;
        }
        for path in observed_paths {
            for owner in dependency_owners(&self.dependency_index, &path) {
                if !self.project_ignore.is_ignored_relative(owner, false) && self.project_dir.join(owner).is_file() {
                    note_importable_target(&mut self.pending_imports, owner, &self.importable_exts);
                }
            }
        }
    }

    pub(super) fn reconcile_filesystem(&mut self, session: &mut EditorSession) {
        if !self.reconciliation.is_pending() {
            return;
        }
        let result = self.reconciliation.attempt(
            Instant::now(),
            self.in_flight.is_some() || self.dependency_index_retry_in_flight,
            || {
                let watcher = AssetWatcher::new(&self.watch_root).map_err(|error| error.to_string())?;
                let mut candidates = self.known_paths.clone();
                candidates.extend(self.dependency_index.keys().cloned());
                candidates.extend(self.dependency_index.values().flatten().cloned());
                candidates.extend(self.pending_imports.pending_paths());
                candidates.extend(self.held_retries.paths().cloned());
                let paths = scan_project(
                    session,
                    &self.project_dir,
                    &self.watch_root,
                    &self.project_ignore,
                    &candidates,
                )?;
                Ok((watcher, paths))
            },
        );
        match result {
            Ok(Some((watcher, paths))) => {
                if let Some(waker) = &self.waker {
                    watcher.set_waker(waker.clone());
                }
                self.watcher = watcher;
                self.absorb_paths(paths);
                record_refresh(
                    &mut self.refresh_hints,
                    &[EditorRefreshHint::Assets, EditorRefreshHint::Console],
                );
            }
            Err(error) => self.report_watch_error(session, &error),
            Ok(None) => {}
        }
    }

    fn report_watch_error(&mut self, session: &mut EditorSession, error: &str) {
        eprintln!("acacia-editor-host: auto-import watcher reconciliation pending: {error}");
        record_console(
            session,
            &mut self.refresh_hints,
            ConsoleEntry::warn(format!("Auto-import watcher reconciliation pending: {error}"), "assets"),
        );
    }
}

#[cfg(test)]
#[path = "../tests/import_watcher/source_scopes.rs"]
mod tests;
