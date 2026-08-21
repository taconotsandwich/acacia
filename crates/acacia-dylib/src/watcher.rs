#[cfg(feature = "hot-reload")]
use core::time::Duration;
#[cfg(feature = "hot-reload")]
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
#[cfg(feature = "hot-reload")]
use std::time::Instant;

#[cfg(feature = "hot-reload")]
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

#[cfg(feature = "hot-reload")]
const DEBOUNCE_MS: u64 = 200;

/// A change event for a watched plugin library.
#[derive(Debug, Clone)]
pub struct WatchEvent {
    pub name: String,
    pub path: PathBuf,
}

/// Watches plugin output directories for dylib changes.
#[cfg(feature = "hot-reload")]
pub struct LibWatcher {
    _watcher: RecommendedWatcher,
    receiver: flume::Receiver<notify::Result<notify::Event>>,
    /// Map from exact dylib path to plugin name.
    tracked: HashMap<PathBuf, String>,
    /// Parent directories already registered with notify.
    watched_dirs: HashSet<PathBuf>,
    /// Last event time per plugin name, for debouncing.
    last_event: HashMap<String, Instant>,
}

#[cfg(feature = "hot-reload")]
impl LibWatcher {
    pub fn new() -> Result<Self, notify::Error> {
        let (tx, rx) = flume::unbounded();
        let watcher = notify::recommended_watcher(move |event| {
            let _ = tx.send(event);
        })?;
        Ok(Self {
            _watcher: watcher,
            receiver: rx,
            tracked: HashMap::new(),
            watched_dirs: HashSet::new(),
            last_event: HashMap::new(),
        })
    }

    /// Start watching a plugin's output directory.
    ///
    /// `name` is the plugin name. `dylib_path` is the full path to the dylib file.
    /// The watcher monitors the parent directory of the dylib.
    pub fn watch(&mut self, name: &str, dylib_path: &Path) -> Result<(), notify::Error> {
        let dir = dylib_path.parent().unwrap_or(dylib_path);
        let dir = dir.to_path_buf();
        if !self.watched_dirs.contains(&dir) {
            self._watcher.watch(&dir, RecursiveMode::NonRecursive)?;
            self.watched_dirs.insert(dir);
        }
        self.tracked
            .insert(dylib_path.to_path_buf(), name.to_owned());
        Ok(())
    }

    /// Stop watching a plugin.
    pub fn unwatch(&mut self, name: &str) {
        let path = self
            .tracked
            .iter()
            .find(|(_, n)| n.as_str() == name)
            .map(|(path, _)| path.clone());
        if let Some(path) = path {
            let dir = path.parent().map(Path::to_path_buf);
            self.tracked.remove(&path);
            self.last_event.remove(name);
            if let Some(dir) = dir {
                let still_tracked = self
                    .tracked
                    .keys()
                    .any(|tracked| tracked.parent() == Some(dir.as_path()));
                if !still_tracked {
                    let _ = self._watcher.unwatch(&dir);
                    self.watched_dirs.remove(&dir);
                }
            }
        }
    }

    /// Non-blocking poll for pending change events.
    ///
    /// Returns deduplicated events with 200ms debounce per plugin.
    pub fn poll(&mut self) -> Vec<WatchEvent> {
        let now = Instant::now();
        let debounce = Duration::from_millis(DEBOUNCE_MS);
        let mut result = Vec::new();

        // Drain all pending filesystem events.
        while let Ok(event_result) = self.receiver.try_recv() {
            let event = match event_result {
                Ok(e) => e,
                Err(_) => continue,
            };

            // Only react to create/modify events (covers write + rename-into-place).
            if !matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                continue;
            }

            for path in &event.paths {
                if let Some(name) = self.tracked.get(path) {
                    // Apply debounce: skip if last event was too recent.
                    let should_emit = self
                        .last_event
                        .get(name.as_str())
                        .is_none_or(|last| now.duration_since(*last) >= debounce);

                    if should_emit {
                        self.last_event.insert(name.clone(), now);
                        result.push(WatchEvent {
                            name: name.clone(),
                            path: path.clone(),
                        });
                    }
                }
            }
        }

        result
    }
}

#[cfg(all(test, feature = "hot-reload"))]
#[path = "tests/watcher/mod.rs"]
mod tests;
