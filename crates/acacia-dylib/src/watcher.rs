#[cfg(feature = "hot-reload")]
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
#[cfg(feature = "hot-reload")]
use std::time::{Duration, Instant};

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

/// Error returned by the no-op watcher in builds without `hot-reload`.
#[cfg(not(feature = "hot-reload"))]
#[derive(Debug)]
pub struct WatchDisabled;

#[cfg(not(feature = "hot-reload"))]
impl std::fmt::Display for WatchDisabled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "hot reload is disabled: acacia-dylib was built without the hot-reload \
             feature ([build.features].hot_reload = false)",
        )
    }
}

#[cfg(not(feature = "hot-reload"))]
impl std::error::Error for WatchDisabled {}

/// No-op `LibWatcher` for builds without the `hot-reload` feature.
///
/// Construction always fails with [`WatchDisabled`]; consumers already treat
/// a failed watcher as "load plugins without hot-reload". The type is
/// uninhabited, so every method past `new` is provably unreachable and
/// compiles to nothing.
#[cfg(not(feature = "hot-reload"))]
#[derive(Debug)]
pub struct LibWatcher {
    unconstructible: std::convert::Infallible,
}

#[cfg(not(feature = "hot-reload"))]
impl LibWatcher {
    pub fn new() -> Result<Self, WatchDisabled> {
        Err(WatchDisabled)
    }

    pub fn watch(&mut self, _name: &str, _dylib_path: &Path) -> Result<(), WatchDisabled> {
        match self.unconstructible {}
    }

    pub fn unwatch(&mut self, _name: &str) {
        match self.unconstructible {}
    }

    pub fn poll(&mut self) -> Vec<WatchEvent> {
        match self.unconstructible {}
    }
}

#[cfg(all(test, not(feature = "hot-reload")))]
mod disabled_tests {
    use super::*;

    #[test]
    fn watcher_construction_reports_hot_reload_disabled() {
        let error = LibWatcher::new().expect_err("disabled watcher must not construct");
        let message = error.to_string();
        assert!(message.contains("hot reload is disabled"));
        assert!(message.contains("hot_reload = false"));
    }
}

#[cfg(all(test, feature = "hot-reload"))]
mod tests {
    use super::*;

    #[test]
    fn watch_tracks_multiple_plugins_in_same_directory() {
        let dir = tempfile::tempdir().expect("tempdir should be created");
        let first = dir.path().join("libfirst.so");
        let second = dir.path().join("libsecond.so");
        std::fs::write(&first, b"first").expect("first fixture should be written");
        std::fs::write(&second, b"second").expect("second fixture should be written");

        let mut watcher = LibWatcher::new().expect("watcher should be created");
        watcher
            .watch("first", &first)
            .expect("first plugin should be watched");
        watcher
            .watch("second", &second)
            .expect("second plugin should be watched");

        assert_eq!(watcher.tracked.len(), 2);
        assert_eq!(watcher.watched_dirs.len(), 1);
        assert_eq!(
            watcher.tracked.get(&first).map(String::as_str),
            Some("first")
        );
        assert_eq!(
            watcher.tracked.get(&second).map(String::as_str),
            Some("second")
        );

        watcher.unwatch("first");
        assert_eq!(watcher.tracked.len(), 1);
        assert!(watcher.watched_dirs.contains(dir.path()));
        assert_eq!(
            watcher.tracked.get(&second).map(String::as_str),
            Some("second")
        );

        watcher.unwatch("second");
        assert!(watcher.tracked.is_empty());
        assert!(watcher.watched_dirs.is_empty());
    }
}
