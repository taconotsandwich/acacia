use super::*;
use crate::clip::streaming::ClipSegmentLoader;
use crate::clip::{AnimationClipLoader3D, ClipTrackStorage};
use acacia_core::Asset;
use acacia_loader::{AssetLoader, HandleState, LoadContext, TomlCatalog};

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
fn unavailable_segment_has_atomic_rest_pose_and_no_root_motion_fallback() {
    use crate::{BoneTransform, PoseBuffer, Skeleton};
    use glam::{Mat4, Vec3};
    let baked = baked();
    let id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(AnimationClipLoader3D);
    let _clip = crate::test_assets::load(&mut server, id, &baked.clip);
    let skeleton = Skeleton::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    let context = ClipSamplingContext::default();
    let mut output = PoseBuffer::from_rest_pose(&skeleton);
    output.transforms[0].translation = Vec3::splat(99.0);
    assert!(
        context
            .sample(
                ClipSource::from(id),
                Some(&server),
                &skeleton,
                0.0,
                0.5,
                &mut output
            )
            .is_none()
    );
    assert_eq!(output.transforms, skeleton.rest_pose);
    assert_eq!(context.take_diagnostics().len(), 1);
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
