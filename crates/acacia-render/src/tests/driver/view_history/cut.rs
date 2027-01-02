use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn a_cut_resolves_the_next_output_at_its_final_pose_without_jitter_or_previous_state() {
    let mut pipeline = pipeline_of("live");
    pipeline.add_feature(Box::new(JitterFeature));
    let mut world = jitter_world(pipeline);
    let outputs = |x| {
        [
            camera_view_output(1, half(0.0), moved(x)),
            camera_view_output(2, half(0.5), moved(x + 10.0)),
        ]
    };
    for x in [1.0, 2.0] {
        render_history_frame(&mut world, 64, &outputs(x));
        world.resource_mut::<PreparedViews>().0.clear();
    }
    world
        .resource_mut::<crate::ViewHistoryStore>()
        .cut_camera(Entity::new(1, 1));
    let mut next = outputs(42.0);
    next.reverse();
    let histories = render_history_frame(&mut world, 64, &next);
    let views = std::mem::take(&mut world.resource_mut::<PreparedViews>().0);
    let other = histories[0].as_ref().unwrap();
    let cut = histories[1].as_ref().unwrap();
    let other_view = views[0].unwrap();
    let cut_view = views[1].unwrap();
    assert_eq!(other.frame_index(), 2);
    assert_eq!(other.previous_view_projection(), Some(moved(12.0)));
    assert_ne!(other_view.jitter, glam::Vec2::ZERO);
    assert_eq!(cut.frame_index(), 0);
    assert!(!cut.is_valid());
    assert_eq!(cut.previous_view_projection(), None);
    assert_eq!(cut_view.view_projection, moved(42.0));
    assert_eq!(cut_view.previous_view_projection, moved(42.0));
    assert_eq!(
        (cut_view.jitter, cut_view.previous_jitter),
        (glam::Vec2::ZERO, glam::Vec2::ZERO)
    );
    let next = prepared_view(&mut world, outputs(43.0)[0].clone());
    assert_eq!(next.previous_view_projection, moved(42.0));
    assert_ne!(next.jitter, glam::Vec2::ZERO);
}
