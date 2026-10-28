use super::*;

#[test]
fn a_cut_restarts_every_output_of_only_its_camera() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let views = [
        camera_view(1, FRAME),
        camera_view(1, ViewTarget::Texture(9)),
        camera_view(1, ViewTarget::Frame(FrameTargetKind::EditorViewport)),
        camera_view(2, FRAME),
    ];
    for frame in 0..2 {
        for (index, &view) in views.iter().enumerate() {
            let history = store.begin(
                view,
                shape(64, 64),
                view_projection(frame as f32 + index as f32),
                &mut pool,
            );
            history
                .state()
                .get_or_default::<AtomicU32>()
                .fetch_add(1, Ordering::Relaxed);
            store.jitter(&view, true);
            store.keep(view, kept("history", texture(index as u64 + 1)), &mut pool);
        }
        store.end_frame(&mut pool);
    }
    let states: Vec<_> = views
        .iter()
        .map(|key| store.state(key).unwrap().clone())
        .collect();
    store.cut_camera(Entity::new(1, 1));
    store.cut_camera(Entity::new(1, 1));

    for &index in &[2, 3, 1, 0] {
        let view = views[index];
        let history = store.begin(
            view,
            shape(64, 64),
            view_projection(40.0 + index as f32),
            &mut pool,
        );
        if index < 3 {
            assert_eq!(history.frame_index(), 0, "a cut must reset every output");
            assert!(!history.is_valid());
            assert_eq!(history.previous_view_projection(), None);
            assert_eq!(history.texture("history"), None);
            assert_ne!(history.state(), &states[index]);
            assert!(history.state().get::<AtomicU32>().is_none());
            assert_eq!(store.jitter(&view, true), (Vec2::ZERO, Vec2::ZERO));
        } else {
            assert_eq!(
                history.frame_index(),
                2,
                "ordinary movement keeps another camera's history"
            );
            assert_eq!(
                history.previous_view_projection(),
                view_projection(1.0 + index as f32)
            );
            assert_eq!(history.texture("history"), Some(texture(index as u64 + 1)));
            assert_eq!(history.state(), &states[index]);
            assert_eq!(
                history
                    .state()
                    .get::<AtomicU32>()
                    .unwrap()
                    .load(Ordering::Relaxed),
                2
            );
        }
    }
    store.end_frame(&mut pool);
    for (index, &view) in views.iter().enumerate().take(3) {
        let history = store.begin(view, shape(64, 64), view_projection(70.0), &mut pool);
        assert_eq!(
            history.frame_index(),
            1,
            "a cut is consumed once per output"
        );
        assert_eq!(
            history.previous_view_projection(),
            view_projection(40.0 + index as f32)
        );
    }
}

#[test]
fn a_cut_wakes_a_settled_view_and_uses_the_next_frame_pose() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let view = camera_view(1, FRAME);
    let first = store.begin(view, shape(64, 64), view_projection(1.0), &mut pool);
    first
        .state()
        .get_or_default::<AtomicU32>()
        .store(9, Ordering::Relaxed);
    store.end_frame(&mut pool);
    assert!(!store.needs_more_frames());

    store.cut_camera(Entity::new(1, 1));
    assert!(
        store.needs_more_frames(),
        "a settled view must render the cut"
    );
    let cut = store.begin(view, shape(64, 64), view_projection(42.0), &mut pool);
    assert_eq!(cut.frame_index(), 0);
    assert_eq!(cut.previous_view_projection(), None);
    assert!(
        cut.state().get::<AtomicU32>().is_none(),
        "inactive effects cannot revive old state"
    );
    assert_eq!(
        cut.state()
            .get_or_default::<crate::RenderConvergence>()
            .stable_frames(),
        0
    );
    store.end_frame(&mut pool);

    let next = store.begin(view, shape(64, 64), view_projection(42.0), &mut pool);
    assert_eq!(next.frame_index(), 1);
    assert_eq!(next.previous_view_projection(), view_projection(42.0));
    assert_eq!(
        next.state()
            .get_or_default::<crate::RenderConvergence>()
            .stable_frames(),
        1
    );
}
