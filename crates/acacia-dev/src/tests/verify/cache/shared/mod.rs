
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
