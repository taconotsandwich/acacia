use core::time::Duration;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use acacia_fs::watch::{
    notify::{self, EventKind, RecursiveMode},
    EventWatcher, WatchBatch,
};

const QUIET_PERIOD: Duration = Duration::from_millis(200);
const RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// A change event for a watched plugin library.
#[derive(Debug, Clone)]
pub struct WatchEvent {
    pub name: String,
    pub path: PathBuf,
}

/// Watches plugin output directories for dylib changes.
pub struct LibWatcher {
    watcher: EventWatcher,
    tracked: HashMap<PathBuf, String>,
    watched_dirs: HashSet<PathBuf>,
    pending: HashMap<PathBuf, Instant>,
    rescan_at: Option<Instant>,
}

impl LibWatcher {
    pub fn new() -> Result<Self, notify::Error> {
        Ok(Self {
            watcher: EventWatcher::new(QUIET_PERIOD)?,
            tracked: HashMap::new(),
            watched_dirs: HashSet::new(),
            pending: HashMap::new(),
            rescan_at: None,
        })
    }

    /// Start watching a plugin's output directory.
    ///
    /// `name` is the plugin name. `dylib_path` is the full path to the dylib file.
    /// The watcher monitors the parent directory of the dylib.
    pub fn watch(&mut self, name: &str, dylib_path: &Path) -> Result<(), notify::Error> {
        let dir = parent_dir(dylib_path);
        if !self.watched_dirs.contains(dir) {
            self.watcher.watch(dir, RecursiveMode::NonRecursive)?;
            self.watched_dirs.insert(dir.to_path_buf());
        }
        self.tracked
            .insert(dylib_path.to_path_buf(), name.to_owned());
        Ok(())
    }

    /// Stop watching a plugin.
    pub fn unwatch(&mut self, name: &str) -> Result<(), notify::Error> {
        let Some(path) = self
            .tracked
            .iter()
            .find(|(_, tracked_name)| tracked_name.as_str() == name)
            .map(|(path, _)| path.clone())
        else {
            return Ok(());
        };
        let dir = parent_dir(&path);
        let shared = self
            .tracked
            .keys()
            .any(|tracked| tracked != &path && parent_dir(tracked) == dir);
        if !shared {
            if let Err(error) = self.watcher.unwatch(dir) {
                self.request_rescan();
                return Err(error);
            }
            self.watched_dirs.remove(dir);
        }
        self.tracked.remove(&path);
        self.pending.remove(&path);
        Ok(())
    }

    pub fn request_rescan(&mut self) {
        self.request_rescan_at(Instant::now());
    }

    fn request_rescan_at(&mut self, now: Instant) {
        let retry_at = now + RETRY_INTERVAL;
        self.rescan_at.get_or_insert(retry_at);
        for path in self.tracked.keys() {
            self.pending.entry(path.clone()).or_insert(retry_at);
        }
    }

    /// Non-blocking poll for pending change events.
    pub fn poll(&mut self) -> Result<Vec<WatchEvent>, Vec<notify::Error>> {
        self.poll_batches(self.watcher.drain(), Instant::now())
    }

    fn poll_batches(
        &mut self,
        batches: Vec<WatchBatch>,
        now: Instant,
    ) -> Result<Vec<WatchEvent>, Vec<notify::Error>> {
        let mut errors = Vec::new();
        for batch in batches {
            match batch {
                Err(batch_errors) => {
                    errors.extend(batch_errors);
                    self.request_rescan_at(now);
                }
                Ok(events) => {
                    for event in events {
                        if event.need_rescan() || matches!(event.kind, EventKind::Any) {
                            self.request_rescan_at(now);
                        }
                        if !matches!(
                            event.kind,
                            EventKind::Any
                                | EventKind::Create(_)
                                | EventKind::Modify(_)
                                | EventKind::Remove(_)
                        ) {
                            continue;
                        }
                        for path in &event.paths {
                            if self.tracked.contains_key(path) {
                                self.pending.insert(path.clone(), now);
                            }
                            if self.watched_dirs.iter().any(|dir| dir.starts_with(path)) {
                                self.request_rescan_at(now);
                            }
                        }
                    }
                }
            }
        }

        if self.rescan_at.is_some_and(|retry_at| retry_at <= now) {
            match self.repair_registrations() {
                Ok(()) => {
                    self.rescan_at = None;
                    for path in self.tracked.keys() {
                        self.pending
                            .entry(path.clone())
                            .or_insert(now + QUIET_PERIOD);
                    }
                }
                Err(watch_errors) => {
                    errors.extend(watch_errors);
                    self.rescan_at = Some(now + RETRY_INTERVAL);
                }
            }
        }

        let ready: Vec<PathBuf> = self
            .pending
            .iter()
            .filter(|(_, retry_at)| **retry_at <= now)
            .map(|(path, _)| path.clone())
            .collect();
        let mut events = Vec::new();
        for path in ready {
            match std::fs::metadata(&path) {
                Ok(metadata) if metadata.is_file() => {
                    if let Some(name) = self.tracked.get(&path) {
                        events.push(WatchEvent {
                            name: name.clone(),
                            path,
                        });
                    }
                }
                result => {
                    let error = match result {
                        Ok(_) => Some(notify::Error::generic("plugin path is not a file")),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                        Err(error) => Some(notify::Error::io(error)),
                    };
                    if let Some(error) = error {
                        errors.push(error.add_path(path.clone()));
                    }
                    if !parent_dir(&path).is_dir() {
                        self.rescan_at.get_or_insert(now + RETRY_INTERVAL);
                    }
                    self.pending.insert(path, now + RETRY_INTERVAL);
                }
            }
        }
        if errors.is_empty() {
            for event in &events {
                self.pending.remove(&event.path);
            }
            Ok(events)
        } else {
            Err(errors)
        }
    }

    fn repair_registrations(&mut self) -> Result<(), Vec<notify::Error>> {
        let mut watcher = EventWatcher::new(QUIET_PERIOD).map_err(|error| vec![error])?;
        let dirs: HashSet<PathBuf> = self
            .tracked
            .keys()
            .map(|path| parent_dir(path).to_path_buf())
            .collect();
        let mut errors = Vec::new();
        for dir in &dirs {
            if let Err(error) = watcher.watch(dir, RecursiveMode::NonRecursive) {
                errors.push(error);
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        self.watcher = watcher;
        self.watched_dirs = dirs;
        Ok(())
    }
}

fn parent_dir(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

#[cfg(test)]
#[path = "tests/watcher/mod.rs"]
mod tests;
