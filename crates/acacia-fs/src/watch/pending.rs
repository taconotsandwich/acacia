use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

use super::notify::{
    event::{ModifyKind, RenameMode},
    EventKind,
};
use super::{DebouncedEvent, WatchBatch};
use notify_debouncer_full::file_id::FileId;

pub(super) enum Message {
    Activity(Vec<PathBuf>, Instant),
    Structural(Vec<PathBuf>, Instant),
    Batch(WatchBatch),
    Link(Vec<PathBuf>),
    Identity(PathBuf, FileId),
}

pub(super) struct PendingEvents {
    receiver: Receiver<Message>,
    quiet: Duration,
    activity: HashMap<PathBuf, Instant>,
    structural: HashMap<PathBuf, Instant>,
    events: Vec<DebouncedEvent>,
    // Quiet is defined per pathname, including reused names in an unsettled
    // rename group. Upstream alone determines file identity and event payloads.
    links: Vec<Vec<PathBuf>>,
    identities: HashMap<FileId, PathBuf>,
}

impl PendingEvents {
    pub(super) fn new(receiver: Receiver<Message>, quiet: Duration) -> Self {
        Self {
            receiver,
            quiet,
            activity: HashMap::new(),
            structural: HashMap::new(),
            events: Vec::new(),
            links: Vec::new(),
            identities: HashMap::new(),
        }
    }

    pub(super) fn drain(&mut self, now: Instant) -> Vec<WatchBatch> {
        let mut batches = Vec::new();
        while let Ok(message) = self.receiver.try_recv() {
            match message {
                Message::Activity(paths, at) => {
                    for path in paths {
                        self.activity.insert(path, at);
                    }
                }
                Message::Structural(paths, at) => {
                    for path in paths {
                        self.structural.insert(path, at);
                    }
                }
                Message::Batch(Ok(events)) => {
                    for event in &events {
                        if matches!(
                            event.kind,
                            EventKind::Modify(ModifyKind::Name(RenameMode::Both))
                        ) {
                            add_link(&mut self.links, event.paths.clone());
                        }
                    }
                    self.events.extend(events);
                }
                Message::Batch(Err(errors)) => batches.push(Err(errors)),
                Message::Link(paths) => add_link(&mut self.links, paths),
                Message::Identity(path, id) => {
                    if let Some(previous) = self.identities.insert(id, path.clone()) {
                        if previous != path {
                            add_link(&mut self.links, vec![previous, path]);
                        }
                    }
                }
            }
        }
        let mut ready = Vec::new();
        let mut blocked = HashSet::new();
        self.events.retain(|event| {
            let paths = related_paths(event.paths.iter().cloned(), &self.links);
            let seen = self
                .activity
                .iter()
                .filter(|(path, _)| paths.iter().any(|root| path.starts_with(root)))
                .map(|(_, at)| *at)
                .chain(self.structural.iter().filter_map(|(root, at)| {
                    paths
                        .iter()
                        .any(|path| path.starts_with(root))
                        .then_some(*at)
                }))
                .fold(event.time, Instant::max);
            let overtakes = paths.iter().any(|path| {
                blocked
                    .iter()
                    .any(|earlier: &PathBuf| overlaps(path, earlier))
            });
            if !overtakes && now.saturating_duration_since(seen) >= self.quiet {
                ready.push(event.clone());
                false
            } else {
                blocked.extend(paths);
                true
            }
        });
        // Older observations cannot delay any event. This also bounds memory
        // when the debouncer suppresses a create/remove pair entirely.
        self.activity
            .retain(|_, seen| now.saturating_duration_since(*seen) < self.quiet);
        self.structural
            .retain(|_, seen| now.saturating_duration_since(*seen) < self.quiet);
        let active = related_paths(
            self.activity
                .keys()
                .chain(self.structural.keys())
                .cloned()
                .chain(
                    self.events
                        .iter()
                        .flat_map(|event| event.paths.iter().cloned()),
                ),
            &self.links,
        );
        self.links
            .retain(|paths| paths.iter().any(|path| active.contains(path)));
        self.identities.retain(|_, path| active.contains(path));
        if !ready.is_empty() {
            batches.push(Ok(ready));
        }
        batches
    }
}

fn add_link(links: &mut Vec<Vec<PathBuf>>, mut paths: Vec<PathBuf>) {
    paths.sort_unstable();
    paths.dedup();
    if paths.len() > 1 && !links.contains(&paths) {
        links.push(paths);
    }
}

fn related_paths(
    paths: impl IntoIterator<Item = PathBuf>,
    links: &[Vec<PathBuf>],
) -> HashSet<PathBuf> {
    let mut paths: HashSet<_> = paths.into_iter().collect();
    loop {
        let previous = paths.len();
        for link in links {
            if link
                .iter()
                .any(|path| paths.iter().any(|candidate| overlaps(path, candidate)))
            {
                paths.extend(link.iter().cloned());
            }
        }
        if previous == paths.len() {
            return paths;
        }
    }
}

fn overlaps(left: &Path, right: &Path) -> bool {
    left.starts_with(right) || right.starts_with(left)
}

#[cfg(test)]
mod tests {
    use super::super::notify::Event;
    use super::*;

    #[test]
    fn repeated_renames_keep_bounded_relations_until_the_paths_settle() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut pending = PendingEvents::new(receiver, Duration::from_millis(400));
        let start = Instant::now();
        let mut rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)));
        rename.paths = vec!["a".into(), "b".into()];
        sender
            .send(Message::Batch(Ok(vec![DebouncedEvent::new(rename, start)])))
            .unwrap();
        for n in 1..=100 {
            let paths = if n % 2 == 0 {
                vec!["a".into(), "b".into()]
            } else {
                vec!["b".into(), "a".into()]
            };
            let now = start + Duration::from_millis(n * 100);
            sender.send(Message::Link(paths)).unwrap();
            sender
                .send(Message::Activity(vec!["b".into()], now))
                .unwrap();
            assert!(pending.drain(now).is_empty());
            assert_eq!(pending.links.len(), 1);
        }
        assert_eq!(
            pending.drain(start + Duration::from_millis(10_400)).len(),
            1
        );
        assert!(pending.links.is_empty());
    }
}
