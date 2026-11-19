use super::*;
use crate::clip::streaming::ClipSegmentLoader;
use crate::clip::{AnimationClipLoader3D, ClipTrackStorage};
use crate::{BoneTransform, PoseBuffer, Skeleton};
use acacia_core::Asset;
use acacia_loader::{AssetLoader, HandleState, LoadContext, TomlCatalog};
use glam::{Mat4, Quat, Vec3};

#[path = "clip_source_residency.rs"]
mod residency;

fn baked() -> crate::clip::streaming::SegmentedClip {
    AnimationClip3D::new(AssetId::NIL, 2.0, 30.0)
        .segmented(AssetId::new(), "", 1.0)
        .unwrap()
}

#[test]
fn pending_availability_is_frozen_and_cancellation_ignores_late_completion() {
    let baked = baked();
    let ClipTrackStorage::Segmented(index) = &baked.clip.tracks else {
        panic!("segmented")
    };
    let reference = &index.segments()[0];
    let pending = Handle::<ClipSegment>::new(reference.id);
    pending.set_loading();
    let mut cache = ClipStreamCache::default();
    cache.entries.insert(
        reference.id,
        Entry {
            handle: pending.clone(),
            sample: None,
            used: false,
            sampled: false,
        },
    );
    let server = AssetServer::new();
    assert!(matches!(
        cache.resolve(&server, reference),
        Err(ClipSampleError::Unavailable { .. })
    ));
    let segment = ClipSegmentLoader
        .load(
            &baked.segments[0].bytes,
            &mut LoadContext::new(reference.id),
        )
        .unwrap();
    assert!(pending.set_loaded(segment));
    assert!(
        matches!(
            cache.resolve(&server, reference),
            Err(ClipSampleError::Unavailable { .. })
        ),
        "one evaluation cannot observe two different availability states"
    );
    cache.begin_frame();
    assert!(cache.resolve(&server, reference).is_ok());
    cache.cancel();
    assert_eq!(cache.active_requests(), 0);
    assert_eq!(
        pending.state(),
        HandleState::Loaded,
        "another consumer's load remains usable"
    );
    assert!(matches!(
        cache.resolve(&server, reference),
        Err(ClipSampleError::Missing { .. })
    ));

    let late = Handle::<ClipSegment>::new(reference.id);
    late.set_loading();
    cache.entries.insert(
        reference.id,
        Entry {
            handle: late.clone(),
            sample: None,
            used: false,
            sampled: false,
        },
    );
    cache.cancel();
    let segment = ClipSegmentLoader
        .load(
            &baked.segments[0].bytes,
            &mut LoadContext::new(reference.id),
        )
        .unwrap();
    late.set_loaded(segment);
    assert!(
        cache.entries.is_empty(),
        "cancelled completion cannot resurrect a request"
    );
}

#[test]
fn segment_handles_pin_active_consumers_then_release_to_existing_eviction_pool() {
    let baked = baked();
    let ClipTrackStorage::Segmented(index) = &baked.clip.tracks else {
        panic!("segmented")
    };
    let reference = &index.segments()[0];
    let mut server = AssetServer::new();
    server.register_loader(ClipSegmentLoader);
    let catalog = format!(
        "schema = 1\n[[groups]]\nid = 1\nfile = 'group.bin'\ncompression = 'none'\n\
        [[entries]]\nasset_id = '{}'\ntype_name = '{}'\ncontent_group = 1\noffset = 0\n\
        compressed_size = 100\nuncompressed_size = 100\nkeys = ['project://segment.acaciadata']\n",
        reference.id,
        ClipSegment::TYPE_NAME
    );
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    drop(server.load_from_bytes::<ClipSegment>(reference.id, &baked.segments[0].bytes));
    let mut first = ClipStreamCache::default();
    let mut second = ClipStreamCache::default();
    drop(first.resolve(&server, reference).unwrap());
    drop(second.resolve(&server, reference).unwrap());
    first.cancel();
    server.update_eviction_pool();
    assert!(
        server.run_eviction(0).is_empty(),
        "other active consumer still pins it"
    );
    second.begin_frame();
    second.finish_frame();
    server.update_eviction_pool();
    assert_eq!(server.run_eviction(0), vec![reference.id]);
    assert!(server.get_handle::<ClipSegment>(reference.id).is_none());
}

#[test]
fn refused_travel_keeps_a_segment_another_sampler_reads() {
    let sampled = AssetId::new();
    let held = AssetId::new();
    let mut cache = ClipStreamCache::default();
    for (id, is_sampled) in [(sampled, true), (held, false)] {
        cache.entries.insert(
            id,
            Entry {
                handle: Handle::new(id),
                sample: None,
                used: true,
                sampled: is_sampled,
            },
        );
    }
    cache.travel = vec![sampled, held];
    cache.hold_travel(&AssetServer::new(), |_| false);
    assert!(
        cache.entries.contains_key(&sampled),
        "one sampler's refused travel is another sampler's current segment"
    );
    assert!(
        !cache.entries.contains_key(&held),
        "the budget refused the prefetch-only hold"
    );
}

/// Two one-second pose segments of a two-second clip whose bone and root move
/// one unit per second along x.
fn moving(owner: AssetId) -> crate::clip::streaming::SegmentedClip {
    use crate::clip::{BoneTrack, RootMotionTrack};
    use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
    let translations = AnimationCurve::new(
        vec![
            Keyframe {
                time: 0.0,
                value: Vec3::ZERO,
            },
            Keyframe {
                time: 2.0,
                value: Vec3::new(2.0, 0.0, 0.0),
            },
        ],
        InterpolationMode::Linear,
    );
    let rotations = AnimationCurve::new(
        vec![Keyframe {
            time: 0.0,
            value: Quat::IDENTITY,
        }],
        InterpolationMode::Linear,
    );
    let mut clip = AnimationClip3D::new(AssetId::NIL, 2.0, 30.0);
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: translations.clone(),
        rotations: rotations.clone(),
        scales: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
    });
    clip.root_motion = Some(RootMotionTrack {
        translations,
        rotations,
    });
    clip.segmented(owner, "", 1.0).unwrap()
}

/// A server with the clip and its first segment loaded.
fn moving_server(id: AssetId, baked: &crate::clip::streaming::SegmentedClip) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(AnimationClipLoader3D);
    server.register_loader(ClipSegmentLoader);
    crate::test_assets::load(&mut server, id, &baked.clip);
    let first = &baked.segments[0];
    crate::test_assets::add_asset_catalog(
        &mut server,
        &[(
            "project://first.acaciadata",
            first.id,
            ClipSegment::TYPE_NAME,
        )],
    );
    assert!(
        server
            .load_from_bytes::<ClipSegment>(first.id, &first.bytes)
            .get()
            .is_some()
    );
    server
}

#[test]
fn morph_weights_come_from_the_segment_the_time_falls_in() {
    use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
    use crate::morph::MorphTrack;
    let owner = AssetId::new();
    let mut clip = AnimationClip3D::new(AssetId::NIL, 2.0, 30.0);
    clip.tracks.resident_mut().unwrap().morphs.push(MorphTrack {
        target_name: "smile".into(),
        weights: AnimationCurve::new(
            vec![
                Keyframe {
                    time: 0.0,
                    value: 0.0,
                },
                Keyframe {
                    time: 2.0,
                    value: 1.0,
                },
            ],
            InterpolationMode::Linear,
        ),
    });
    let id = AssetId::new();
    let baked = clip.segmented(owner, "", 1.0).unwrap();
    let server = moving_server(id, &baked);
    let handle = server.load::<AnimationClip3D>(id);
    assert!(handle.get().is_some());
    let mut scratch = ClipSamplingScratch::default();
    let read = |time, scratch: &mut ClipSamplingScratch| {
        let source = ClipSource::from(id).resolve(&server, AssetId::NIL).unwrap();
        let mut weights = Vec::new();
        let sampled = source.sample_morphs(time, scratch, |name, weight| {
            weights.push((name.to_string(), weight));
        });
        sampled.map(|()| weights)
    };

    let weights = read(0.5, &mut scratch).unwrap();
    assert_eq!(weights.len(), 1);
    assert_eq!(weights[0].0, "smile");
    close(weights[0].1, 0.25);

    // The second segment is not resident until it is loaded.
    assert!(read(1.5, &mut scratch).is_err());
    let second = &baked.segments[1];
    let segment = server.load_from_bytes::<ClipSegment>(second.id, &second.bytes);
    assert!(segment.get().is_some());
    let weights = read(1.5, &mut scratch).unwrap();
    close(weights[0].1, 0.75);
}

fn one_bone() -> Skeleton {
    Skeleton::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    )
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}

#[test]
fn pending_segment_keeps_root_motion_and_range_and_holds_each_samplers_pose() {
    let id = AssetId::new();
    let baked = moving(id);
    let second = baked.segments[1].id;
    let mut server = moving_server(id, &baked);
    // Depending on the loaded clip parks the segment as loading until the next
    // dependency pass.
    let catalog = format!(
        "schema = 1\n[[groups]]\nid = 1\nfile = 'group.bin'\ncompression = 'none'\n\
        [[entries]]\nasset_id = '{second}'\ntype_name = '{}'\ncontent_group = 1\noffset = 0\n\
        compressed_size = 0\nuncompressed_size = 0\ndependencies = ['{id}']\n\
        keys = ['project://second.acaciadata']\n",
        ClipSegment::TYPE_NAME
    );
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    let pending = server.load_from_bytes::<ClipSegment>(second, &baked.segments[1].bytes);
    assert_eq!(pending.state(), HandleState::Loading);

    let skeleton = one_bone();
    // Returns the delta and the sampled bone x of one sampler's frame.
    let sample = |context: &ClipSamplingContext, cursor_offset, previous, cursor| {
        let mut output = PoseBuffer::from_rest_pose(&skeleton);
        output.transforms[0].translation = Vec3::splat(99.0);
        let delta = context.sample(
            ClipSampler::Cursor(cursor_offset),
            ClipSource::from(id),
            Some(&server),
            &skeleton,
            previous,
            cursor,
            &mut output,
        );
        (delta, output.transforms[0].translation.x)
    };
    let next = |context: ClipSamplingContext| {
        ClipSamplingContext::new(AssetId::NIL, context.into_scratch())
    };

    let context = ClipSamplingContext::default();
    let (delta, x) = sample(&context, 0, 0.0, 0.5);
    assert!(delta.is_some());
    close(x, 0.5);
    close(sample(&context, 4, 0.0, 0.5).1, 0.5);
    assert!(context.take_diagnostics().is_empty());

    let context = next(context);
    let (delta, x) = sample(&context, 0, 0.5, 1.25);
    let delta = delta.expect("root motion needs only the resident clip header");
    let expected = baked.clip.root_motion_delta(0.5, 1.25);
    assert_eq!(delta.translation, expected.translation);
    assert_eq!(delta.rotation, expected.rotation);
    close(delta.translation.x, 0.75);
    close(x, 0.5);
    let (delta, x) = sample(&context, 8, 1.0, 1.25);
    assert!(delta.is_some());
    assert_eq!(
        x, 0.0,
        "a sampler without a previous pose shows the rest pose"
    );
    let diagnostics = context.take_diagnostics();
    assert_eq!(diagnostics.len(), 2);
    for diagnostic in &diagnostics {
        assert!(
            matches!(
                diagnostic.error,
                ClipSampleError::SegmentPending { clip, segment } if clip == id && segment == second
            ),
            "{diagnostic}"
        );
    }

    let context = next(context);
    close(sample(&context, 0, 1.25, 1.5).1, 0.5);
    assert_eq!(
        sample(&context, 4, 0.5, 1.25).1,
        0.0,
        "a pose its sampler did not use last frame is dropped"
    );
    assert_eq!(context.take_diagnostics().len(), 2);

    close(sample(&context, 16, 0.0, 0.25).1, 0.25);
    context.reset_cursor(0);
    close(sample(&context, 0, 1.5, 1.6).1, 0.0);
    close(sample(&context, 16, 0.25, 1.5).1, 0.25);
    assert_eq!(context.take_diagnostics().len(), 2);

    server.process_dependencies();
    assert_eq!(pending.state(), HandleState::Loaded);
    let context = next(context);
    let (delta, x) = sample(&context, 0, 1.5, 1.75);
    close(delta.unwrap().translation.x, 0.25);
    close(x, 1.75);
    assert!(context.take_diagnostics().is_empty());
}

#[test]
fn deleted_or_absent_segment_fails_without_root_motion_or_held_pose() {
    let id = AssetId::new();
    let baked = moving(id);
    let server = moving_server(id, &baked);
    let skeleton = one_bone();
    let mut output = PoseBuffer::from_rest_pose(&skeleton);
    let context = ClipSamplingContext::default();
    assert!(
        context
            .sample(
                ClipSampler::Cursor(0),
                ClipSource::from(id),
                Some(&server),
                &skeleton,
                0.0,
                0.5,
                &mut output,
            )
            .is_some()
    );

    server.mark_missing(baked.segments[0].id);
    let context = ClipSamplingContext::new(AssetId::NIL, context.into_scratch());
    // The deleted first segment, then the second, which no catalog lists.
    for (previous, cursor) in [(0.5, 0.75), (1.0, 1.25)] {
        output.transforms[0].translation = Vec3::splat(99.0);
        assert!(
            context
                .sample(
                    ClipSampler::Cursor(0),
                    ClipSource::from(id),
                    Some(&server),
                    &skeleton,
                    previous,
                    cursor,
                    &mut output,
                )
                .is_none()
        );
        assert_eq!(output.transforms, skeleton.rest_pose);
    }
    let diagnostics = context.take_diagnostics();
    assert_eq!(diagnostics.len(), 2);
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| matches!(diagnostic.error, ClipSampleError::Missing { .. }))
    );
}

#[test]
fn cancelling_an_in_flight_provider_load_does_not_reactivate_the_consumer() {
    use acacia_loader::{AssetProvider, CatalogEntry, GroupDescriptor};
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    struct GatedProvider {
        started: mpsc::SyncSender<()>,
        release: Mutex<mpsc::Receiver<()>>,
        bytes: Vec<u8>,
    }
    impl AssetProvider for GatedProvider {
        fn can_serve(&self, _: &GroupDescriptor, _: &CatalogEntry) -> bool {
            true
        }
        fn fetch(
            &self,
            _: &GroupDescriptor,
            _: &CatalogEntry,
        ) -> Result<Vec<u8>, acacia_loader::AssetError> {
            self.started.send(()).unwrap();
            self.release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(10))
                .unwrap();
            Ok(self.bytes.clone())
        }
    }
    struct Completion(mpsc::SyncSender<()>);
    impl std::task::Wake for Completion {
        fn wake(self: Arc<Self>) {
            let _ = self.0.try_send(());
        }
    }

    let baked = baked();
    let ClipTrackStorage::Segmented(index) = &baked.clip.tracks else {
        panic!("segmented")
    };
    let reference = &index.segments()[0];
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    let mut server = AssetServer::new();
    server.register_loader(ClipSegmentLoader);
    crate::test_assets::add_asset_catalog(
        &mut server,
        &[(
            "project://segment.acaciadata",
            reference.id,
            ClipSegment::TYPE_NAME,
        )],
    );
    server.add_provider(GatedProvider {
        started: started_tx,
        release: Mutex::new(release_rx),
        bytes: baked.segments[0].bytes.clone(),
    });
    let mut cache = ClipStreamCache::default();
    std::thread::scope(|scope| {
        let request = scope.spawn(|| server.load::<ClipSegment>(reference.id));
        started_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(
            cache.resolve(&server, reference),
            Err(ClipSampleError::Unavailable { .. })
        ));
        let shared = server.get_handle::<ClipSegment>(reference.id).unwrap();
        let (completed_tx, completed_rx) = mpsc::sync_channel(1);
        shared.add_waker(std::task::Waker::from(Arc::new(Completion(completed_tx))));
        cache.cancel();
        release_tx.send(()).unwrap();
        let request = request.join().unwrap();
        if shared.get().is_none() {
            completed_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        assert!(request.get().is_some());
        assert_eq!(cache.active_requests(), 0);
        cache.begin_frame();
        assert!(
            cache.resolve(&server, reference).is_ok(),
            "only a new explicit request resumes this consumer"
        );
    });
}
