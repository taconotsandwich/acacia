use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Mutex, MutexGuard},
};

use super::StepCache;
#[cfg(test)]
use super::StepCacheEntry;

pub(crate) struct SharedStepCacheEntry<'a> {
    pub(crate) cache: &'a SharedStepCache,
    pub(crate) fingerprint: &'a str,
    // False under --all: recorded passes are ignored, fresh ones still recorded.
    pub(crate) reuse: bool,
}

pub(crate) trait StepCacheAccess {
    fn fingerprint(&self) -> &str;
    fn reuse(&self) -> bool;
    fn contains_with_artifacts(
        &self,
        step_id: &str,
        evidence_policy: &str,
        artifact_digests: &BTreeMap<String, String>,
    ) -> bool;
    fn record_with_artifacts(
        &mut self,
        step_id: &str,
        evidence_policy: &str,
        artifact_digests: BTreeMap<String, String>,
    );
}

#[cfg(test)]
impl StepCacheAccess for StepCacheEntry<'_> {
    fn fingerprint(&self) -> &str {
        self.fingerprint
    }

    fn reuse(&self) -> bool {
        self.reuse
    }

    fn contains_with_artifacts(
        &self,
        step_id: &str,
        evidence_policy: &str,
        artifact_digests: &BTreeMap<String, String>,
    ) -> bool {
        self.cache.contains_with_artifacts(
            step_id,
            evidence_policy,
            self.fingerprint,
            artifact_digests,
        )
    }

    fn record_with_artifacts(
        &mut self,
        step_id: &str,
        evidence_policy: &str,
        artifact_digests: BTreeMap<String, String>,
    ) {
        self.cache.record_with_artifacts(
            step_id,
            evidence_policy,
            self.fingerprint,
            artifact_digests,
        );
        self.cache.save();
    }
}

impl StepCacheAccess for SharedStepCacheEntry<'_> {
    fn fingerprint(&self) -> &str {
        self.fingerprint
    }

    fn reuse(&self) -> bool {
        self.reuse
    }

    fn contains_with_artifacts(
        &self,
        step_id: &str,
        evidence_policy: &str,
        artifact_digests: &BTreeMap<String, String>,
    ) -> bool {
        self.cache.contains_with_artifacts(
            step_id,
            evidence_policy,
            self.fingerprint,
            artifact_digests,
        )
    }

    fn record_with_artifacts(
        &mut self,
        step_id: &str,
        evidence_policy: &str,
        artifact_digests: BTreeMap<String, String>,
    ) {
        self.cache.record_with_artifacts(
            step_id,
            evidence_policy,
            self.fingerprint,
            artifact_digests,
        );
    }
}

#[derive(Debug)]
pub(crate) struct SharedStepCache {
    cache: Mutex<StepCache>,
}

impl SharedStepCache {
    pub(crate) fn load(root: &Path) -> Self {
        Self {
            cache: Mutex::new(StepCache::load(root)),
        }
    }

    pub(crate) fn with<R>(&self, inspect: impl FnOnce(&StepCache) -> R) -> R {
        inspect(&self.lock())
    }

    fn contains_with_artifacts(
        &self,
        step_id: &str,
        evidence_policy: &str,
        fingerprint: &str,
        artifact_digests: &BTreeMap<String, String>,
    ) -> bool {
        self.lock()
            .contains_with_artifacts(step_id, evidence_policy, fingerprint, artifact_digests)
    }

    fn record_with_artifacts(
        &self,
        step_id: &str,
        evidence_policy: &str,
        fingerprint: &str,
        artifact_digests: BTreeMap<String, String>,
    ) {
        let mut cache = self.lock();
        cache.record_with_artifacts(step_id, evidence_policy, fingerprint, artifact_digests);
        cache.save();
    }

    fn lock(&self) -> MutexGuard<'_, StepCache> {
        self.cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        panic::{catch_unwind, AssertUnwindSafe},
        sync::{Arc, Barrier},
        thread,
    };

    use super::{SharedStepCache, StepCache};

    #[test]
    fn shared_cache_serializes_write_through_updates() {
        let temp = tempfile::tempdir().expect("create temporary workspace");
        let cache = Arc::new(SharedStepCache::load(temp.path()));
        let start = Arc::new(Barrier::new(3));
        let handles = [("first", "fingerprint-one"), ("second", "fingerprint-two")]
            .into_iter()
            .map(|(step_id, fingerprint)| {
                let cache = Arc::clone(&cache);
                let start = Arc::clone(&start);
                thread::spawn(move || {
                    start.wait();
                    cache.record_with_artifacts(
                        step_id,
                        "maintenance-command",
                        fingerprint,
                        BTreeMap::new(),
                    );
                })
            })
            .collect::<Vec<_>>();

        start.wait();
        for handle in handles {
            handle.join().expect("cache writer should not panic");
        }

        let reloaded = StepCache::load(temp.path());
        assert!(reloaded.contains("first", "fingerprint-one"));
        assert!(reloaded.contains("second", "fingerprint-two"));
    }

    #[test]
    fn shared_cache_recovers_after_an_inspector_panics() {
        let temp = tempfile::tempdir().expect("create temporary workspace");
        let cache = SharedStepCache::load(temp.path());

        let panic = catch_unwind(AssertUnwindSafe(|| {
            cache.with(|_| panic!("poison shared cache"));
        }));
        assert!(panic.is_err());

        cache.record_with_artifacts(
            "after-panic",
            "maintenance-command",
            "fingerprint",
            BTreeMap::new(),
        );
        assert!(StepCache::load(temp.path()).contains("after-panic", "fingerprint"));
    }
}
