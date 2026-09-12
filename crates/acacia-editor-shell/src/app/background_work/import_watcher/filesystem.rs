use std::time::Instant;

use super::reconciliation::{record_known_path, scan_project};
use super::settled::settled_changes;
use super::*;

impl ImportWatcher {
    pub(super) fn drain_fs_events(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
    ) {
        let changes = settled_changes(&self.watch_root, self.watcher.drain());
        if changes.rescan {
            self.reconciliation.request();
        }
        for error in changes.errors {
            self.report_watch_error(window, session, floating_windows, &error);
        }
        self.absorb_paths(changes.paths);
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
        let pending_targets = self.pending_imports.pending_paths();
        self.deferred_dependency_events
            .note_later_targets(&pending_targets);
        if self.in_flight.is_some()
            || self.dependency_index_retry_in_flight
            || self.pending_imports.has_pending()
        {
            self.deferred_dependency_events.defer_paths(
                observed_paths,
                &pending_targets,
                &self.dependency_index,
            );
            return;
        }
        for path in observed_paths {
            for owner in dependency_owners(&self.dependency_index, &path) {
                if self.project_dir.join(owner).is_file() {
                    note_importable_target(&mut self.pending_imports, owner, &self.importable_exts);
                }
            }
        }
    }

    pub(super) fn reconcile_filesystem(
        &mut self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        thumbnails: &ThumbnailCache,
    ) {
        if !self.reconciliation.is_pending() {
            return;
        }
        let result = self.reconciliation.attempt(
            Instant::now(),
            self.in_flight.is_some() || self.dependency_index_retry_in_flight,
            || {
                let watcher =
                    AssetWatcher::new(&self.watch_root).map_err(|error| error.to_string())?;
                let mut candidates = self.known_paths.clone();
                candidates.extend(self.dependency_index.keys().cloned());
                candidates.extend(self.dependency_index.values().flatten().cloned());
                candidates.extend(self.pending_imports.pending_paths());
                candidates.extend(self.held_retries.paths().cloned());
                let paths = scan_project(
                    &mut session.borrow_mut(),
                    &self.project_dir,
                    &self.watch_root,
                    &candidates,
                )?;
                Ok((watcher, paths))
            },
        );
        match result {
            Ok(Some((watcher, paths))) => {
                self.watcher = watcher;
                self.absorb_paths(paths);
                sync_hints(
                    window,
                    session,
                    floating_windows,
                    thumbnails,
                    &[EditorRefreshHint::Assets, EditorRefreshHint::Console],
                );
            }
            Err(error) => self.report_watch_error(window, session, floating_windows, &error),
            Ok(None) => {}
        }
    }

    fn report_watch_error(
        &self,
        window: &MainWindow,
        session: &Rc<RefCell<EditorSession>>,
        floating_windows: &FloatingWindows,
        error: &str,
    ) {
        eprintln!("acacia-editor-shell: auto-import watcher reconciliation pending: {error}");
        push_console_entry_synced(
            window,
            session,
            floating_windows,
            ConsoleEntry::warn(
                format!("Auto-import watcher reconciliation pending: {error}"),
                "assets",
            ),
        );
    }
}
