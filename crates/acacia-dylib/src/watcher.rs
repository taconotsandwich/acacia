use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

const DEBOUNCE_MS: u64 = 200;

/// A change event for a watched plugin library.
#[derive(Debug, Clone)]
pub struct WatchEvent {
    pub name: String,
    pub path: PathBuf,
}

/// Watches plugin output directories for dylib changes.
pub struct LibWatcher {
    _watcher: RecommendedWatcher,
    receiver: flume::Receiver<notify::Result<notify::Event>>,
    /// Map from watched directory to (plugin_name, dylib_path).
    tracked: HashMap<PathBuf, (String, PathBuf)>,
    /// Last event time per plugin name, for debouncing.
    last_event: HashMap<String, Instant>,
}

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
            last_event: HashMap::new(),
        })
    }

    /// Start watching a plugin's output directory.
    ///
    /// `name` is the plugin name. `dylib_path` is the full path to the dylib file.
    /// The watcher monitors the parent directory of the dylib.
    pub fn watch(&mut self, name: &str, dylib_path: &Path) -> Result<(), notify::Error> {
        let dir = dylib_path.parent().unwrap_or(dylib_path);
        self._watcher.watch(dir, RecursiveMode::NonRecursive)?;
        self.tracked.insert(
            dir.to_path_buf(),
            (name.to_owned(), dylib_path.to_path_buf()),
        );
        Ok(())
    }

    /// Stop watching a plugin.
    pub fn unwatch(&mut self, name: &str) {
        let dir = self
            .tracked
            .iter()
            .find(|(_, (n, _))| n == name)
            .map(|(d, _)| d.clone());
        if let Some(dir) = dir {
            let _ = self._watcher.unwatch(&dir);
            self.tracked.remove(&dir);
            self.last_event.remove(name);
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
                // Find which tracked plugin this path belongs to.
                let parent = path.parent().unwrap_or(path);
                if let Some((name, dylib_path)) = self.tracked.get(parent) {
                    // Check if the changed file is actually the dylib we care about.
                    if path == dylib_path.as_path() {
                        // Apply debounce: skip if last event was too recent.
                        let should_emit = self
                            .last_event
                            .get(name.as_str())
                            .is_none_or(|last| now.duration_since(*last) >= debounce);

                        if should_emit {
                            self.last_event.insert(name.clone(), now);
                            result.push(WatchEvent {
                                name: name.clone(),
                                path: dylib_path.clone(),
                            });
                        }
                    }
                }
            }
        }

        result
    }
}
