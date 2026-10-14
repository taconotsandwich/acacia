use super::*;
use acacia_loader::{AssetEvent, AssetMemoryConfig, Bytes, BytesLoader, ResidentFootprint};

#[test]
fn seek_releases_segments_without_invalidating_another_sampler() {
    let id = AssetId::new();
    let baked = moving(id);
    let server = moving_server(id, &baked);
    let header = server.get_handle::<AnimationClip3D>(id).unwrap();
    let ClipTrackStorage::Segmented(index) = &baked.clip.tracks else {
        panic!()
    };
    for segment in &baked.segments {
        drop(server.load_from_bytes::<ClipSegment>(segment.id, &segment.bytes));
    }
    let mut first = ClipStreamCache::default();
    let mut second = ClipStreamCache::default();
    first.resolve(&server, &index.segments()[0]).unwrap();
    let reader = second.resolve(&server, &index.segments()[0]).unwrap();
    let baseline = server.resident_memory().total_bytes();
    first.begin_frame();
    first.resolve(&server, &index.segments()[1]).unwrap();
    first.finish_frame();
    let config = AssetMemoryConfig {
        budget_mb: 0,
        unreferenced_pool_mb: 0,
    };
    assert!(server.enforce_memory_budget(&config).is_none());
    assert_eq!(server.resident_memory().total_bytes(), baseline);
    second.cancel();
    server.enforce_memory_budget(&config);
    assert!(
        server
            .get_handle::<ClipSegment>(index.segments()[0].id)
            .is_some()
    );
    let mut output = PoseBuffer::from_rest_pose(&one_bone());
    reader.tracks.sample(0.75, &one_bone(), &mut output);
    close(output.transforms[0].translation.x, 0.75);
    drop(reader);
    server.drain_events();
    server.enforce_memory_budget(&config);
    assert!(server.drain_events().iter().any(
        |event| matches!(event, AssetEvent::Unloaded { id } if *id == index.segments()[0].id)
    ));
    assert!(
        server
            .get_handle::<ClipSegment>(index.segments()[0].id)
            .is_none()
    );
    // A backwards seek reloads the same identity and reproduces the pose.
    let segment = &baked.segments[0];
    drop(server.load_from_bytes::<ClipSegment>(segment.id, &segment.bytes));
    first.begin_frame();
    first
        .resolve(&server, &index.segments()[0])
        .unwrap()
        .tracks
        .sample(0.25, &one_bone(), &mut output);
    first.finish_frame();
    close(output.transforms[0].translation.x, 0.25);
    first.cancel();
    drop(header);
    server.enforce_memory_budget(&config);
    assert_eq!(server.resident_memory().total_bytes(), 0);
}

#[test]
fn byte_pressure_preserves_prefetch_pins_until_the_count_budget_releases_them() {
    let baked = baked();
    let ClipTrackStorage::Segmented(index) = &baked.clip.tracks else {
        panic!()
    };
    let mut server = AssetServer::new();
    server.register_loader(ClipSegmentLoader);
    server.register_loader(BytesLoader);
    let pressure = server.load_from_bytes::<Bytes>(AssetId::new(), &vec![0; 2 * 1024 * 1024]);
    for segment in &baked.segments {
        drop(server.load_from_bytes::<ClipSegment>(segment.id, &segment.bytes));
        assert_eq!(
            server.resident_footprint(segment.id),
            Some(ResidentFootprint::SerializedEstimate(
                segment.bytes.len() as u64
            ))
        );
    }
    let mut cache = ClipStreamCache::default();
    cache.resolve(&server, &index.segments()[0]).unwrap();
    cache.travel = vec![index.segments()[1].id];
    cache.hold_travel(&server, |_| true);
    let config = AssetMemoryConfig {
        budget_mb: 1,
        unreferenced_pool_mb: 256,
    };
    assert!(server.enforce_memory_budget(&config).is_some());
    assert!(
        server
            .get_handle::<ClipSegment>(index.segments()[1].id)
            .is_some()
    );
    cache.hold_travel(&server, |_| false);
    assert!(server.enforce_memory_budget(&config).is_some());
    assert!(
        server
            .get_handle::<ClipSegment>(index.segments()[1].id)
            .is_none()
    );
    assert!(
        server
            .get_handle::<ClipSegment>(index.segments()[0].id)
            .is_some()
    );
    cache.cancel();
    drop(pressure);
    let config = AssetMemoryConfig {
        budget_mb: 1,
        unreferenced_pool_mb: 0,
    };
    assert!(server.enforce_memory_budget(&config).is_none());
    assert_eq!(server.resident_memory().total_bytes(), 0);
}

#[test]
fn failed_and_changed_revisions_keep_the_old_reader_until_its_final_release() {
    let baked = baked();
    let ClipTrackStorage::Segmented(index) = &baked.clip.tracks else {
        panic!()
    };
    let reference = &index.segments()[0];
    let mut server = AssetServer::new();
    server.register_loader(ClipSegmentLoader);
    drop(server.load_from_bytes::<ClipSegment>(reference.id, &baked.segments[0].bytes));
    let mut cache = ClipStreamCache::default();
    let old = cache.resolve(&server, reference).unwrap();
    let baseline = server.resident_memory().total_bytes();
    assert!(
        server
            .perform_reload(reference.id, b"invalid segment")
            .is_err()
    );
    assert_eq!(server.resident_memory().total_bytes(), baseline);
    server
        .perform_reload(reference.id, &baked.segments[1].bytes)
        .unwrap();
    cache.begin_frame();
    assert!(
        matches!(cache.resolve(&server, reference), Err(ClipSampleError::LoadFailed { asset, .. }) if asset == reference.id)
    );
    assert_eq!(server.resident_memory().retained_revisions.allocations, 1);
    assert!(old.matches(reference));
    cache.cancel();
    server.run_eviction(0);
    assert_eq!(server.resident_memory().total_bytes(), baseline);
    drop(old);
    assert_eq!(server.resident_memory().total_bytes(), 0);
}
