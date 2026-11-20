use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

#[test]
fn builds_once_for_same_key() {
    let cell = PostPipelineCell::<u32>::new();
    let key = PostPipelineKey::variant_only(true, Default::default());
    let builds = AtomicU32::new(0);

    for _ in 0..5 {
        let v = cell.get_or_build(key, || {
            builds.fetch_add(1, Ordering::Relaxed);
            42
        });
        assert_eq!(*v, 42);
    }
    assert_eq!(builds.load(Ordering::Relaxed), 1);
}

#[test]
fn rebuilds_when_key_changes() {
    let cell = PostPipelineCell::<bool>::new();
    let builds = AtomicU32::new(0);

    let _ = cell.get_or_build(
        PostPipelineKey::variant_only(false, Default::default()),
        || {
            builds.fetch_add(1, Ordering::Relaxed);
            false
        },
    );
    let _ = cell.get_or_build(
        PostPipelineKey::variant_only(true, Default::default()),
        || {
            builds.fetch_add(1, Ordering::Relaxed);
            true
        },
    );
    // A second call with the second key reuses it.
    let _ = cell.get_or_build(
        PostPipelineKey::variant_only(true, Default::default()),
        || {
            builds.fetch_add(1, Ordering::Relaxed);
            true
        },
    );
    assert_eq!(builds.load(Ordering::Relaxed), 2);
}

#[test]
fn distinct_target_formats_are_distinct_keys() {
    let a = PostPipelineKey {
        device: Default::default(),
        supports_f16: true,
        target_format: TextureFormat::Rgba16Float,
        sample_count: 1,
    };
    let b = PostPipelineKey {
        device: Default::default(),
        supports_f16: true,
        target_format: TextureFormat::Rgba8Unorm,
        sample_count: 1,
    };
    assert_ne!(a, b);
}
