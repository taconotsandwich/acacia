use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub(super) type ImportDependencyIndex = BTreeMap<String, Vec<String>>;

/// How long the queue goes without a new source before its sources leave as
/// one batch. The watch already settles each path for 400 ms, which folds
/// repeated saves of one file; this window joins the different files of one
/// burst, which settle up to a debouncer tick (100 ms) apart plus the spread
/// of the saves. Every batch commits one generation and compiles the project's
/// changed shaders once, so a burst compiles them once.
pub(super) const BATCH_QUIET: Duration = Duration::from_millis(250);

/// Settled project-relative source paths waiting for the single import worker.
#[derive(Default)]
pub(super) struct PendingImports {
    pending: BTreeSet<String>,
    /// A source was noted since the last [`Self::next_batch`].
    joined: bool,
    /// The tick that last saw a source join.
    joined_at: Option<Instant>,
}

impl PendingImports {
    pub(super) fn note(&mut self, path: String) {
        self.pending.insert(path);
        self.joined = true;
    }

    pub(super) fn forget(&mut self, path: &str) {
        self.pending.retain(|queued| !import_path_matches(queued, path));
    }

    pub(super) fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        self.pending.retain(|path| keep(path));
    }

    /// Take every queued source once the worker is free and none has joined
    /// for [`BATCH_QUIET`]. A tick notes its sources before it asks, so a
    /// source noted since the last call joined at `now`.
    pub(super) fn next_batch(&mut self, in_flight: bool, now: Instant) -> Option<Vec<String>> {
        if std::mem::take(&mut self.joined) {
            self.joined_at = Some(now);
        }
        let settling = self
            .joined_at
            .is_some_and(|joined| now.saturating_duration_since(joined) < BATCH_QUIET);
        if in_flight || settling || self.pending.is_empty() {
            return None;
        }
        Some(std::mem::take(&mut self.pending).into_iter().collect())
    }

    pub(super) fn due(&self, now: Instant) -> Option<Instant> {
        if self.pending.is_empty() {
            return None;
        }
        if self.joined {
            return Some(now);
        }
        let ready_at = self.joined_at.map_or(now, |joined| joined + BATCH_QUIET);
        Some(ready_at.max(now))
    }

    pub(super) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub(super) fn pending_paths(&self) -> BTreeSet<String> {
        self.pending.clone()
    }
}

#[derive(Default)]
pub(super) struct HeldImportRetries {
    batches: Vec<HeldImportRetry>,
}

struct HeldImportRetry {
    paths: BTreeSet<String>,
    unavailable: BTreeSet<String>,
}

impl HeldImportRetries {
    #[cfg(test)]
    pub(super) fn hold(&mut self, paths: impl IntoIterator<Item = String>) {
        self.hold_with_unavailable(paths, std::iter::empty());
    }

    pub(super) fn hold_with_unavailable(
        &mut self,
        paths: impl IntoIterator<Item = String>,
        unavailable: impl IntoIterator<Item = String>,
    ) {
        let mut held = HeldImportRetry {
            paths: paths.into_iter().collect(),
            unavailable: unavailable.into_iter().collect(),
        };
        held.unavailable.retain(|path| held.paths.contains(path));
        if held.paths.is_empty() {
            return;
        }
        self.batches.retain(|batch| {
            if batch.paths.is_disjoint(&held.paths) {
                true
            } else {
                held.paths.extend(batch.paths.iter().cloned());
                held.unavailable.extend(batch.unavailable.iter().cloned());
                false
            }
        });
        self.batches.push(held);
    }

    pub(super) fn merge_if_intersects(&mut self, batch: Vec<String>) -> Vec<String> {
        let mut ready = batch.into_iter().collect::<BTreeSet<_>>();
        self.batches.retain(|held| {
            if held.paths.is_disjoint(&ready) {
                true
            } else if held.unavailable.is_empty() {
                ready.extend(held.paths.iter().cloned());
                false
            } else {
                ready.retain(|path| !held.unavailable.contains(path));
                true
            }
        });
        ready.into_iter().collect()
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &String> {
        self.batches.iter().flat_map(|batch| &batch.paths)
    }

    pub(super) fn mark_unavailable(&mut self, path: &str) {
        for batch in &mut self.batches {
            batch.unavailable.extend(
                batch
                    .paths
                    .iter()
                    .filter(|queued| import_path_matches(queued, path))
                    .cloned(),
            );
        }
    }

    pub(super) fn mark_available(&mut self, path: &str) {
        for batch in &mut self.batches {
            batch.unavailable.remove(path);
        }
    }

    pub(super) fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        for batch in &mut self.batches {
            batch.paths.retain(|path| keep(path));
            batch.unavailable.retain(|path| batch.paths.contains(path));
        }
        self.batches.retain(|batch| !batch.paths.is_empty());
    }
}

pub(super) fn import_path_matches(candidate: &str, path: &str) -> bool {
    candidate == path
        || candidate
            .strip_prefix(path)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

#[derive(Default)]
pub(super) struct DeferredDependencyEvents {
    paths: BTreeMap<String, DeferredDependencyEvent>,
}

#[derive(Default)]
struct DeferredDependencyEvent {
    handled: BTreeSet<String>,
    owners: BTreeSet<String>,
}

impl DeferredDependencyEvents {
    pub(super) fn defer_paths(
        &mut self,
        paths: impl IntoIterator<Item = String>,
        handled_after_event: &BTreeSet<String>,
        index: &ImportDependencyIndex,
    ) {
        for path in paths {
            let event = self.paths.entry(path.clone()).or_default();
            event.handled.extend(handled_after_event.iter().cloned());
            event.owners.extend(dependency_owners(index, &path).cloned());
        }
    }

    pub(super) fn note_later_targets(&mut self, targets: &BTreeSet<String>) {
        for event in self.paths.values_mut() {
            event.handled.extend(targets.iter().cloned());
        }
    }

    pub(super) fn resolve_after_refresh(&mut self, index: &ImportDependencyIndex) -> Vec<String> {
        let mut targets = BTreeSet::new();
        for (path, event) in std::mem::take(&mut self.paths) {
            targets.extend(
                event
                    .owners
                    .iter()
                    .chain(dependency_owners(index, &path))
                    .filter(|owner| !event.handled.contains(*owner))
                    .cloned(),
            );
        }
        targets.into_iter().collect()
    }
}

pub(super) fn dependency_owners<'a>(
    index: &'a ImportDependencyIndex,
    path: &'a str,
) -> impl Iterator<Item = &'a String> {
    index
        .iter()
        .filter(move |(input, _)| import_path_matches(input, path))
        .flat_map(|(_, owners)| owners)
}

pub(super) fn apply_dependency_index_refresh(
    current: &mut ImportDependencyIndex,
    deferred: &mut DeferredDependencyEvents,
    refreshed: Result<ImportDependencyIndex, String>,
) -> Result<Vec<String>, String> {
    let refreshed = refreshed?;
    *current = refreshed;
    Ok(deferred.resolve_after_refresh(current))
}

#[derive(Default)]
pub(super) struct PendingReconciliation {
    pending: bool,
    last_error: Option<String>,
    retry_at: Option<Instant>,
}

impl PendingReconciliation {
    pub(super) fn request(&mut self) {
        self.pending = true;
    }

    pub(super) fn is_pending(&self) -> bool {
        self.pending
    }

    pub(super) fn attempt<T>(
        &mut self,
        now: Instant,
        in_flight: bool,
        scan: impl FnOnce() -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        if !self.pending || in_flight || self.retry_at.is_some_and(|retry_at| now < retry_at) {
            return Ok(None);
        }
        match scan() {
            Ok(result) => {
                self.pending = false;
                self.last_error = None;
                self.retry_at = None;
                Ok(Some(result))
            }
            Err(error) => {
                self.retry_at = Some(now + Duration::from_millis(400));
                if self.last_error.as_ref() == Some(&error) {
                    return Ok(None);
                }
                self.last_error = Some(error.clone());
                Err(error)
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/import_watcher/pending/mod.rs"]
mod tests;
