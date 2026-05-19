use std::path::PathBuf;

use notify::{Event as NotifyEvent, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

#[derive(Debug, Clone)]
pub enum WatchEvent {
    Created(PathBuf),
    Modified(PathBuf),
    Removed(PathBuf),
}

pub struct AssetWatcher {
    _watcher: RecommendedWatcher,
    rx: flume::Receiver<WatchEvent>,
}

impl acacia_ecs::Resource for AssetWatcher {}

impl AssetWatcher {
    pub fn new(watch_dir: impl Into<PathBuf>) -> Result<Self, notify::Error> {
        let (tx, rx) = flume::unbounded();
        let watch_dir = watch_dir.into();

        let mut watcher =
            notify::recommended_watcher(move |result: Result<NotifyEvent, notify::Error>| {
                if let Ok(event) = result {
                    for path in event.paths {
                        let watch_event = match event.kind {
                            EventKind::Create(_) => Some(WatchEvent::Created(path)),
                            EventKind::Modify(_) => Some(WatchEvent::Modified(path)),
                            EventKind::Remove(_) => Some(WatchEvent::Removed(path)),
                            _ => None,
                        };
                        if let Some(e) = watch_event {
                            let _ = tx.send(e);
                        }
                    }
                }
            })?;

        watcher.watch(&watch_dir, RecursiveMode::Recursive)?;

        Ok(Self {
            _watcher: watcher,
            rx,
        })
    }

    pub fn try_recv(&self) -> Option<WatchEvent> {
        self.rx.try_recv().ok()
    }

    pub fn drain(&self) -> Vec<WatchEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            events.push(event);
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn make_temp_dir() -> PathBuf {
        let id = acacia_core::AssetId::new();
        let dir = std::env::temp_dir().join(format!("acacia-watcher-test-{}", id));
        fs::create_dir_all(&dir).expect("create temp dir");
        // Canonicalize to resolve symlinks (e.g. /var -> /private/var on macOS).
        fs::canonicalize(&dir).unwrap_or(dir)
    }

    fn canon(p: &PathBuf) -> PathBuf {
        fs::canonicalize(p).unwrap_or_else(|_| p.clone())
    }

    #[test]
    fn watcher_detects_file_create() {
        let watch_dir = make_temp_dir();

        let watcher = AssetWatcher::new(&watch_dir).expect("create watcher");

        let new_file = watch_dir.join("created.txt");
        fs::write(&new_file, b"new file content").expect("write file");

        std::thread::sleep(Duration::from_millis(500));

        let expected = canon(&new_file);
        let events = watcher.drain();
        let has_create = events.iter().any(|e| match e {
            WatchEvent::Created(p) => canon(p) == expected,
            _ => false,
        });
        assert!(
            has_create,
            "expected a Created event for {:?}, got: {:?}",
            expected, events
        );

        fs::remove_dir_all(&watch_dir).ok();
    }

    #[test]
    fn watcher_detects_file_modify() {
        let watch_dir = make_temp_dir();

        let file = watch_dir.join("existing.txt");
        fs::write(&file, b"initial content").expect("write initial");

        let watcher = AssetWatcher::new(&watch_dir).expect("create watcher");

        std::thread::sleep(Duration::from_millis(100));
        watcher.drain();

        fs::write(&file, b"modified content").expect("modify file");

        std::thread::sleep(Duration::from_millis(500));

        let expected = canon(&file);
        let events = watcher.drain();
        let has_modify = events.iter().any(|e| match e {
            WatchEvent::Modified(p) => canon(p) == expected,
            _ => false,
        });
        assert!(
            has_modify,
            "expected a Modified event for {:?}, got: {:?}",
            expected, events
        );

        fs::remove_dir_all(&watch_dir).ok();
    }
}
