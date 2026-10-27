use std::sync::atomic::{AtomicU32, Ordering};

use glam::Vec3;

use super::*;

const FRAME: ViewTarget = ViewTarget::Frame(FrameTargetKind::GameView);

fn camera_view(camera: u32, target: ViewTarget) -> ViewKey {
    ViewKey {
        camera: Some(Entity::new(camera, 1)),
        kind: Some(CameraSourceKind::Camera3D),
        target,
    }
}

fn shape(width: u32, height: u32) -> ViewShape {
    ViewShape {
        render_size: (width, height),
        output_size: (width, height),
        renderer: None,
    }
}

fn view_projection(x: f32) -> Option<Mat4> {
    Some(Mat4::from_translation(Vec3::new(x, 0.0, 0.0)))
}

fn texture(bits: u64) -> TextureHandle {
    // SAFETY: the store only compares and hands back handles; none of these
    // is resolved against a texture store.
    unsafe { TextureHandle::from_bits(bits) }
}

fn kept(name: &str, texture: TextureHandle) -> Vec<(String, TextureHandle)> {
    vec![(name.to_owned(), texture)]
}

#[test]
fn a_view_rendered_in_consecutive_frames_counts_them_and_keeps_its_previous_view_projection() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let view = camera_view(1, FRAME);

    let first = store.begin(view, shape(64, 64), view_projection(1.0), &mut pool);
    assert_eq!(first.key(), view);
    assert_eq!(first.frame_index(), 0);
    assert!(!first.is_valid());
    assert_eq!(first.previous_view_projection(), None);
    store.end_frame(&mut pool);

    for (frame, x) in [(1, 2.0), (2, 3.0)] {
        let history = store.begin(view, shape(64, 64), view_projection(x), &mut pool);
        assert_eq!(history.frame_index(), frame);
        assert!(history.is_valid());
        assert_eq!(history.previous_view_projection(), view_projection(x - 1.0));
        store.end_frame(&mut pool);
    }
}

#[test]
fn each_camera_and_render_texture_keeps_its_own_history() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let views = [
        camera_view(1, FRAME),
        camera_view(2, FRAME),
        camera_view(1, ViewTarget::Texture(9)),
        camera_view(1, ViewTarget::Frame(FrameTargetKind::EditorViewport)),
        ViewKey {
            camera: None,
            kind: None,
            target: FRAME,
        },
    ];

    for (index, &view) in views.iter().enumerate() {
        store.begin(
            view,
            shape(64, 64),
            view_projection(index as f32),
            &mut pool,
        );
        store.keep(view, kept("history", texture(index as u64 + 1)), &mut pool);
    }
    store.end_frame(&mut pool);

    for (index, &view) in views.iter().enumerate() {
        let history = store.begin(view, shape(64, 64), None, &mut pool);
        assert_eq!(history.frame_index(), 1, "{view:?}");
        assert_eq!(
            history.previous_view_projection(),
            view_projection(index as f32),
            "{view:?}"
        );
        assert_eq!(
            history.texture("history"),
            Some(texture(index as u64 + 1)),
            "{view:?}"
        );
    }
}

#[test]
fn a_view_rendered_at_another_size_or_with_another_renderer_starts_over() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let view = camera_view(1, FRAME);
    let renderer = AssetId::from_stable_name("view_history.renderer");
    let half_scale = ViewShape {
        render_size: (32, 32),
        ..shape(64, 64)
    };
    let with_renderer = ViewShape {
        renderer: Some(renderer),
        ..shape(64, 64)
    };

    for next in [shape(48, 64), half_scale, with_renderer] {
        store.begin(view, shape(64, 64), view_projection(1.0), &mut pool);
        store.keep(view, kept("history", texture(1)), &mut pool);
        store.end_frame(&mut pool);

        let history = store.begin(view, next, view_projection(2.0), &mut pool);
        assert_eq!(history.frame_index(), 0, "{next:?}");
        assert_eq!(history.previous_view_projection(), None, "{next:?}");
        assert_eq!(history.texture("history"), None, "{next:?}");
        store.end_frame(&mut pool);
    }
}

#[test]
fn a_view_no_output_rendered_in_a_frame_is_forgotten_without_touching_the_others() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let (first, second) = (camera_view(1, FRAME), camera_view(2, FRAME));

    for view in [first, second] {
        store.begin(view, shape(64, 64), None, &mut pool);
    }
    store.end_frame(&mut pool);
    store.begin(first, shape(64, 64), None, &mut pool);
    store.end_frame(&mut pool);
    assert!(store.contains(&first));
    assert!(!store.contains(&second));

    // A camera that comes back starts over; the one that kept rendering
    // goes on.
    let first_history = store.begin(first, shape(64, 64), None, &mut pool);
    let second_history = store.begin(second, shape(64, 64), None, &mut pool);
    assert_eq!(first_history.frame_index(), 2);
    assert_eq!(second_history.frame_index(), 0);
}

#[test]
fn a_kept_texture_reaches_only_the_next_frame_of_its_view() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let view = camera_view(1, FRAME);

    store.begin(view, shape(64, 64), None, &mut pool);
    store.keep(view, kept("history", texture(1)), &mut pool);
    store.end_frame(&mut pool);

    let history = store.begin(view, shape(64, 64), None, &mut pool);
    assert_eq!(history.texture("history"), Some(texture(1)));
    assert_eq!(history.texture("other"), None);
    store.keep(view, kept("history", texture(2)), &mut pool);
    store.end_frame(&mut pool);

    let history = store.begin(view, shape(64, 64), None, &mut pool);
    assert_eq!(history.texture("history"), Some(texture(2)));
    store.keep(view, Vec::new(), &mut pool);
    store.end_frame(&mut pool);

    let history = store.begin(view, shape(64, 64), None, &mut pool);
    assert_eq!(history.texture("history"), None);
    assert_eq!(history.frame_index(), 3);
}

#[test]
fn a_views_state_outlasts_a_change_of_shape_and_goes_with_the_view() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let (view, other) = (camera_view(1, FRAME), camera_view(2, FRAME));
    let count = |state: Option<&ViewState>| {
        state
            .and_then(ViewState::get::<AtomicU32>)
            .map(|count| count.load(Ordering::Relaxed))
    };

    let history = store.begin(view, shape(64, 64), None, &mut pool);
    history
        .state()
        .get_or_default::<AtomicU32>()
        .fetch_add(1, Ordering::Relaxed);
    history
        .state()
        .get_or_default::<AtomicU32>()
        .fetch_add(1, Ordering::Relaxed);
    let beside = store.begin(other, shape(64, 64), None, &mut pool);
    assert_eq!(count(Some(beside.state())), None);
    store.end_frame(&mut pool);

    // A resize starts the view's history over and keeps its state; the view
    // that did not render is forgotten with its state.
    let resized = store.begin(view, shape(48, 64), None, &mut pool);
    assert_eq!(resized.frame_index(), 0);
    assert_eq!(count(Some(resized.state())), Some(2));
    assert_eq!(count(store.state(&view)), Some(2));
    store.end_frame(&mut pool);
    assert_eq!(store.state(&other), None);
    let held: Vec<_> = store
        .states()
        .map(|(&key, state)| (key, count(Some(state))))
        .collect();
    assert_eq!(held, vec![(view, Some(2))]);

    store.end_frame(&mut pool);
    let back = store.begin(view, shape(48, 64), None, &mut pool);
    assert_eq!(count(Some(back.state())), None);
}

#[test]
fn a_scene_edit_restarts_stability_before_the_next_same_camera_frame() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let key = camera_view(1, FRAME);
    store.begin(key, shape(64, 64), view_projection(1.0), &mut pool);
    store.begin(key, shape(64, 64), view_projection(1.0), &mut pool);
    store.invalidate_convergence();
    let history = store.begin(key, shape(64, 64), view_projection(1.0), &mut pool);
    let convergence = history.state().get_or_default::<crate::RenderConvergence>();
    assert_eq!(convergence.stable_frames(), 0);
    store.begin(key, shape(64, 64), view_projection(1.0), &mut pool);
    assert_eq!(convergence.stable_frames(), 1);
}

#[test]
fn animation_keeps_interactive_views_live_without_extending_finite_capture_work() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let key = camera_view(1, FRAME);
    let history = store.begin(key, shape(64, 64), view_projection(1.0), &mut pool);
    let demand = history.state().get_or_default::<crate::RenderConvergence>();
    demand.request_frames(2);
    demand.request_animation_frame();
    assert_eq!(demand.finite_remaining_frames(), 2);
    assert_eq!(demand.remaining_frames(), 2);
    assert!(store.needs_more_convergence_frames());
    store.end_frame(&mut pool);

    store.begin(key, shape(64, 64), view_projection(1.0), &mut pool);
    assert_eq!(
        demand.remaining_frames(),
        0,
        "each rendered frame expires old demand"
    );
    demand.request_animation_frame();
    assert!(!store.needs_more_convergence_frames());
    assert!(store.needs_more_frames());
    store.end_frame(&mut pool);

    let mut world = acacia_ecs::World::new();
    world.insert_resource(store);
    assert!(!crate::camera_is_converged(&world, key.camera.unwrap()));
    let store = world.resource_mut::<ViewHistoryStore>();
    store.begin(key, shape(64, 64), view_projection(1.0), &mut pool);
    assert!(
        !store.needs_more_frames(),
        "disabled animation cannot leave demand behind"
    );
    store.end_frame(&mut pool);
    store.end_frame(&mut pool);
    assert!(!store.contains(&key));
    assert!(!store.needs_more_convergence_frames());
}

mod cut;
