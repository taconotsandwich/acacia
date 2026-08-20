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
#[path = "tests/watcher/mod.rs"]
mod tests;
