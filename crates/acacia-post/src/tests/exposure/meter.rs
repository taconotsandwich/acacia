use super::*;

#[test]
fn a_delayed_old_histogram_cannot_finish_a_changed_views_convergence() {
    let meter = LuminanceMeter::default();
    let histogram = LuminanceHistogram {
        bins: [1; 256],
        pre_exposure: 1.0,
    };
    let at = |value| SubmissionId::new(value).unwrap();
    // The CPU sees submission 1 while two older-view measurements are
    // still in flight. A changed view needs a later measurement.
    {
        let mut ring = meter.ring();
        ring.latest = Some((at(1), histogram.clone()));
        ring.last_submitted = Some(at(3));
    }
    assert!(meter.latest_current().is_some());
    meter.expect_new_measurement();
    for submission in 1..=3 {
        meter.ring().latest = Some((at(submission), histogram.clone()));
        assert!(meter.latest_current().is_none(), "old measurement {submission}");
        assert!(meter.latest().is_some(), "adaptation still has a measurement");
    }
    meter.ring().latest = Some((at(4), histogram));
    assert!(meter.latest_current().is_some(), "the new view has reached the CPU");
}

#[test]
fn an_automatic_camera_adapts_to_the_newest_luminance_of_its_views() {
    use acacia_ecs::World;
    use acacia_gpu::TexturePool;
    use acacia_render::camera::ExposureMode;
    use acacia_render::{CameraSourceKind, FrameTargetKind, ViewHistoryStore, ViewKey, ViewShape, ViewTarget};
    use acacia_render3d::{AutomaticExposure, Camera3D, ExposureSettings};

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let camera = world.spawn();
    let settings = ExposureSettings {
        mode: Some(ExposureMode::Automatic),
        ..ExposureSettings::default()
    };
    world.add_component(
        camera,
        Camera3D {
            exposure: settings,
            ..Camera3D::default()
        },
    );
    let lit_bin = |bin: usize| {
        let mut bins = [0; 256];
        bins[bin] = 10;
        LuminanceHistogram {
            bins,
            pre_exposure: 1.0,
        }
    };
    let (older, newer) = (lit_bin(100), lit_bin(160));

    // The game view measured submission 1, the editor viewport submission 2.
    let mut store = ViewHistoryStore::default();
    for (target, submission, histogram) in [
        (FrameTargetKind::GameView, 1, older),
        (FrameTargetKind::EditorViewport, 2, newer.clone()),
    ] {
        let key = ViewKey {
            camera: Some(camera),
            kind: Some(CameraSourceKind::Camera3D),
            target: ViewTarget::Frame(target),
        };
        let shape = ViewShape {
            render_size: (64, 64),
            output_size: (64, 64),
            renderer: None,
        };
        let history = store.begin(key, shape, None, &mut TexturePool::new());
        history.state().get_or_default::<LuminanceMeter>().ring().latest =
            Some((SubmissionId::new(submission).unwrap(), histogram));
    }
    store.end_frame(&mut TexturePool::new());
    world.insert_resource(store);

    crate::exposure::adapt_camera_exposure(&mut world);

    let (low, high) = settings.metered_fractions();
    let expected = settings.automatic_target_ev100(newer.average_log2_luminance(low, high).unwrap());
    let adapted = world
        .get_resource::<AutomaticExposure>()
        .and_then(|exposure| exposure.ev100(camera));
    assert_eq!(adapted, Some(expected));
}
