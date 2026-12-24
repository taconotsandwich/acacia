use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
    task::Waker,
    time::{Duration, Instant},
};

use super::notify::{
    EventKind,
    event::{ModifyKind, RenameMode},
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
    // What the next drain hands over: the failures the watcher reported and
    // the events that have settled.
    failed: Vec<Vec<super::notify::Error>>,
    settled: Vec<DebouncedEvent>,
    // Who hears that a drain has something to hand over, and whether it was
    // told of what `failed` and `settled` hold.
    waker: Option<Waker>,
    announced: bool,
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
            failed: Vec::new(),
            settled: Vec::new(),
            waker: None,
            announced: false,
        }
    }

    /// Hand over the failures and every event that has settled by `now`.
    pub(super) fn drain(&mut self, now: Instant) -> Vec<WatchBatch> {
        self.settle(now);
        self.announced = false;
        let mut batches: Vec<WatchBatch> = self.failed.drain(..).map(Err).collect();
        if !self.settled.is_empty() {
            batches.push(Ok(std::mem::take(&mut self.settled)));
        }
        batches
    }

    /// Have `waker` told of what a drain has to hand over, of what waits now
    /// as well.
    pub(super) fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
        self.announced = false;
    }

    /// The waker to wake, when a drain has something to hand over that it was
    /// not told of. Returning it counts as telling it; the caller wakes it
    /// after unlocking.
    pub(super) fn announce(&mut self) -> Option<Waker> {
        if self.announced || (self.failed.is_empty() && self.settled.is_empty()) {
            return None;
        }
        let waker = self.waker.clone()?;
        self.announced = true;
        Some(waker)
    }

    /// Fold in what the channel holds and set aside every event that has
    /// settled by `now`. Returns when the first event still held can settle.
    pub(super) fn settle(&mut self, now: Instant) -> Option<Instant> {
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
                        if matches!(event.kind, EventKind::Modify(ModifyKind::Name(RenameMode::Both))) {
                            add_link(&mut self.links, event.paths.clone());
                        }
                    }
                    self.events.extend(events);
                }
                Message::Batch(Err(errors)) => self.failed.push(errors),
                Message::Link(paths) => add_link(&mut self.links, paths),
                Message::Identity(path, id) => {
                    if let Some(previous) = self.identities.insert(id, path.clone())
                        && previous != path
                    {
                        add_link(&mut self.links, vec![previous, path]);
                    }
                }
            }
        }
        let mut next: Option<Instant> = None;
        let mut blocked = HashSet::new();
        self.events.retain(|event| {
            let paths = related_paths(event.paths.iter().cloned(), &self.links);
            let seen = self
                .activity
                .iter()
                .filter(|(path, _)| paths.iter().any(|root| path.starts_with(root)))
                .map(|(_, at)| *at)
                .chain(
                    self.structural
                        .iter()
                        .filter_map(|(root, at)| paths.iter().any(|path| path.starts_with(root)).then_some(*at)),
                )
                .fold(event.time, Instant::max);
            let overtakes = paths
                .iter()
                .any(|path| blocked.iter().any(|earlier: &PathBuf| overlaps(path, earlier)));
            if !overtakes && now.saturating_duration_since(seen) >= self.quiet {
                self.settled.push(event.clone());
                false
            } else {
                // An event held behind an earlier one settles with it, so only
                // a time still ahead says when to look again.
                if let Some(at) = seen.checked_add(self.quiet).filter(|at| *at > now) {
                    next = Some(next.map_or(at, |next| next.min(at)));
                }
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
                .chain(self.events.iter().flat_map(|event| event.paths.iter().cloned())),
            &self.links,
        );
        self.links
            .retain(|paths| paths.iter().any(|path| active.contains(path)));
        self.identities.retain(|_, path| active.contains(path));
        next
    }
}

fn add_link(links: &mut Vec<Vec<PathBuf>>, mut paths: Vec<PathBuf>) {
    paths.sort_unstable();
    paths.dedup();
    if paths.len() > 1 && !links.contains(&paths) {
        links.push(paths);
    }
}

fn related_paths(paths: impl IntoIterator<Item = PathBuf>, links: &[Vec<PathBuf>]) -> HashSet<PathBuf> {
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
#[path = "../tests/watch/pending/mod.rs"]
mod tests;
