use std::collections::{BTreeMap, HashSet};

use acacia_asset::AssetKey;
use acacia_import_protocol::ImportFailure;
use acacia_project::manifest::ImportCacheRetry;

/// A source whose import cache entry a batch cleared and imported again from
/// source, after a step that read the entry failed.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetriedImport {
    /// The source, by its path in the project, such as `assets/hero.png`.
    pub source_path: String,
    /// The failure that made the batch clear the entry.
    pub first_attempt: ImportFailure,
}

/// The import cache entries a failed step read.
pub(super) enum CacheRead {
    /// The action's own entry: its shared cache hit or the shared entry a store
    /// found already there, or its current local record.
    Own,
    /// The published objects of these sources, which the importer read.
    Dependencies(Vec<AssetKey>),
}

/// The failure of one import action, with the cache entries the failed step
/// read when a stale entry could explain it. The failure is boxed so a
/// step's `Result` stays small.
pub(super) struct RunFailure {
    pub(super) failure: Box<ImportFailure>,
    pub(super) cache_read: Option<CacheRead>,
}

impl From<ImportFailure> for RunFailure {
    fn from(failure: ImportFailure) -> Self {
        Self {
            failure: Box::new(failure),
            cache_read: None,
        }
    }
}

impl RunFailure {
    /// `failure` of a step that read the action's own cache entry when
    /// `read_own` holds.
    pub(super) fn reading_own(failure: ImportFailure, read_own: bool) -> Self {
        Self {
            failure: Box::new(failure),
            cache_read: read_own.then_some(CacheRead::Own),
        }
    }
}

/// A failed action the next attempt imports again, with the sources whose
/// cache entries it clears first.
pub(super) struct StaleFailure {
    pub(super) failure: ImportFailure,
    pub(super) suspects: Vec<AssetKey>,
}

/// What one batch has cleared and imported from source across its attempts.
///
/// Until release the engine keeps action identities when compiled data
/// changes shape, so a cache entry can hold bytes an older engine wrote. A
/// failure of a step that read an entry clears the entries it read; the next
/// attempt imports those sources from source. A source is cleared at most
/// once, so the attempts end.
pub(super) struct CacheRetry {
    mode: ImportCacheRetry,
    cleared: BTreeMap<AssetKey, ImportFailure>,
    produced: HashSet<AssetKey>,
}

impl CacheRetry {
    pub(super) fn new(mode: ImportCacheRetry) -> Self {
        Self {
            mode,
            cleared: BTreeMap::new(),
            produced: HashSet::new(),
        }
    }

    /// A batch that starts with `source` cleared because of `failure`.
    pub(super) fn with_cleared(source: AssetKey, failure: ImportFailure) -> Self {
        let mut retry = Self::new(ImportCacheRetry::Once);
        retry.cleared.insert(source, failure);
        retry
    }

    /// Whether `source` imports from source, bypassing its cache entries.
    pub(super) fn is_cleared(&self, source: &AssetKey) -> bool {
        self.cleared.contains_key(source)
    }

    /// Records that a worker imported `source` from source in this batch, so
    /// its published objects are not suspects.
    pub(super) fn record_produced(&mut self, source: AssetKey) {
        self.produced.insert(source);
    }

    /// `failure` as the batch reports it, carrying the failure that cleared
    /// `source` when one did.
    pub(super) fn final_failure(&self, source: &AssetKey, failure: ImportFailure) -> ImportFailure {
        match self.cleared.get(source) {
            Some(first) => failure.with_first_attempt(first.clone()),
            None => failure,
        }
    }

    /// The stale failure the next attempt retries, or the failure the batch
    /// reports when no cleared entry could change the outcome.
    pub(super) fn classify(&self, source: &AssetKey, failure: RunFailure) -> Result<StaleFailure, ImportFailure> {
        let RunFailure { failure, cache_read } = failure;
        let failure = *failure;
        if self.mode == ImportCacheRetry::Off || self.is_cleared(source) {
            return Err(self.final_failure(source, failure));
        }
        let suspects = match cache_read {
            None => return Err(failure),
            Some(CacheRead::Own) => vec![source.clone()],
            Some(CacheRead::Dependencies(dependencies)) => {
                let stale = dependencies
                    .into_iter()
                    .filter(|dependency| !self.produced.contains(dependency) && !self.is_cleared(dependency))
                    .collect::<Vec<_>>();
                if stale.is_empty() {
                    return Err(failure);
                }
                std::iter::once(source.clone()).chain(stale).collect()
            }
        };
        Ok(StaleFailure { failure, suspects })
    }

    /// Clears the suspects of `stale`, each with the first failure that named
    /// it, and returns the sources cleared now.
    pub(super) fn clear(&mut self, stale: Vec<StaleFailure>) -> Vec<AssetKey> {
        let mut cleared = Vec::new();
        for StaleFailure { failure, suspects } in stale {
            for suspect in suspects {
                if !self.cleared.contains_key(&suspect) {
                    self.cleared.insert(suspect.clone(), failure.clone());
                    cleared.push(suspect);
                }
            }
        }
        cleared.sort();
        cleared
    }

    /// The sources this batch cleared and imported again.
    pub(super) fn retried(&self) -> Vec<RetriedImport> {
        self.cleared
            .iter()
            .map(|(source, failure)| RetriedImport {
                source_path: source.path_without_scheme().to_string(),
                first_attempt: failure.clone(),
            })
            .collect()
    }
}
