use super::*;

/// Acquires `source` from `shared`, counting the builds it takes.
fn acquire(shared: &mut SharedBuffers<u32, u32>, source: &Arc<u32>, builds: &mut usize) -> Option<(GpuBufferId, u32)> {
    shared.acquire(source, |value| {
        *builds += 1;
        Some((GpuBufferId::PLACEHOLDER, value * 2))
    })
}

#[test]
fn a_shared_buffer_is_built_once_and_lives_until_its_last_user_releases_it() {
    let mut shared = SharedBuffers::new();
    let mut buffers = BufferStore::new();
    let source = Arc::new(21);
    let mut builds = 0;

    assert_eq!(
        acquire(&mut shared, &source, &mut builds),
        Some((GpuBufferId::PLACEHOLDER, 42))
    );
    assert_eq!(
        acquire(&mut shared, &source, &mut builds),
        Some((GpuBufferId::PLACEHOLDER, 42))
    );
    assert_eq!(builds, 1);

    shared.release(&source, &mut buffers);
    acquire(&mut shared, &source, &mut builds);
    assert_eq!(builds, 1, "one user still held the buffer");

    shared.release(&source, &mut buffers);
    shared.release(&source, &mut buffers);
    acquire(&mut shared, &source, &mut builds);
    assert_eq!(builds, 2, "the last release dropped the buffer");
}

#[test]
fn equal_values_behind_different_arcs_share_nothing() {
    let mut shared = SharedBuffers::new();
    let mut builds = 0;
    acquire(&mut shared, &Arc::new(1), &mut builds);
    acquire(&mut shared, &Arc::new(1), &mut builds);
    assert_eq!(builds, 2);
}

#[test]
fn a_failed_build_holds_nothing() {
    let mut shared = SharedBuffers::<u32, u32>::new();
    let mut buffers = BufferStore::new();
    let source = Arc::new(3);
    assert_eq!(shared.acquire(&source, |_| None), None);

    // Releasing what was never acquired leaves later users unaffected.
    shared.release(&source, &mut buffers);
    let mut builds = 0;
    acquire(&mut shared, &source, &mut builds);
    acquire(&mut shared, &source, &mut builds);
    assert_eq!(builds, 1);
}
