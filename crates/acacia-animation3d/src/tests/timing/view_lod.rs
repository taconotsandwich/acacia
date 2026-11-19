use super::motion_replay::motion_scene;
use super::*;
use crate::tags::TagEventType;
use acacia_render3d::LodIndex;

/// A mesh under `animator` the renderer drew at `lod`. Without a visibility
/// resource every mesh counts as seen.
fn mesh(app: &mut App, animator: Entity, lod: u8) {
    let entity = app.world.spawn();
    app.world.insert(entity, Parent(animator));
    app.world.insert(entity, LodIndex(lod));
}

/// Evaluations left until the motion-matching node queries again. A query
/// restarts it at the query rate minus one.
fn query_countdown(app: &App, entity: Entity) -> u16 {
    let animator = app.world.get::<Animator3D>(entity).unwrap();
    u16::from_le_bytes(animator.graph_instance.state[14..16].try_into().unwrap())
}

fn set_lod(app: &mut App, entity: Entity, mode: AnimationLodMode, level: u8) {
    let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    animator.lod_mode = mode;
    animator.lod_level = level;
}

/// Everything a tick simulated that does not name an asset: the node's clip
/// selection, cursor and query countdown, the applied root motion and the tag
/// events.
type Simulated = (Vec<u8>, LocalTransform3D, Vec<(String, TagEventType)>);

fn simulated(app: &mut App, entity: Entity) -> Simulated {
    let state = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .state
        .clone();
    let root = *app.world.get::<LocalTransform3D>(entity).unwrap();
    app.world.swap_events();
    let events = app
        .world
        .read_events::<AnimationTagEvent>()
        .map(|events| {
            events
                .iter()
                .map(|event| (event.tag_name.clone(), event.event_type))
                .collect()
        })
        .unwrap_or_default();
    (state, root, events)
}

#[test]
fn view_lod_never_changes_when_a_fixed_animator_queries() {
    let (mut near, near_entity, _) = motion_scene();
    let (mut far, far_entity, _) = motion_scene();
    mesh(&mut near, near_entity, 0);
    mesh(&mut far, far_entity, 2);
    let mut events = 0;
    for _ in 0..12 {
        tick(&mut near, 0.1, FrameExecution::UpdateAndRender);
        tick(&mut far, 0.1, FrameExecution::UpdateAndRender);
        let expected = simulated(&mut near, near_entity);
        assert_eq!(simulated(&mut far, far_entity), expected);
        events += expected.2.len();
    }
    assert!(events > 0);
    let far_animator = far.world.get::<Animator3D>(far_entity).unwrap();
    assert_eq!(far_animator.lod_level, 2);
}

#[test]
fn frame_animator_queries_at_its_view_level_rate() {
    let (mut app, entity, _) = motion_scene();
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .update_mode = AnimationUpdateMode::Frame;
    mesh(&mut app, entity, 1);
    // A render before the first update lets the view see the mesh in time.
    app.schedule
        .run_frame(&mut app.world, FrameExecution::RenderOnly);
    let rate = app.world.resource::<MotionMatchLodConfig>().lod1_query_rate as u16;
    assert_ne!(
        rate,
        app.world.resource::<MotionMatchLodConfig>().lod0_query_rate as u16
    );
    let mut countdowns = Vec::new();
    for _ in 0..2 * rate {
        tick(&mut app, 0.1, FrameExecution::UpdateAndRender);
        countdowns.push(query_countdown(&app, entity));
    }
    assert_eq!(app.world.get::<Animator3D>(entity).unwrap().lod_level, 1);
    let expected: Vec<u16> = (0..2 * rate).map(|index| rate - 1 - index % rate).collect();
    assert_eq!(countdowns, expected);
}

#[test]
fn manual_level_two_stops_a_fixed_animators_queries() {
    let (mut manual, manual_entity, _) = motion_scene();
    let (mut view, view_entity, _) = motion_scene();
    set_lod(&mut manual, manual_entity, AnimationLodMode::Manual, 2);
    set_lod(&mut view, view_entity, AnimationLodMode::View, 2);
    let rate = view
        .world
        .resource::<MotionMatchLodConfig>()
        .lod0_query_rate as u16;
    let mut view_queries = 0;
    for _ in 0..6 {
        tick(&mut manual, 0.1, FrameExecution::UpdateOnly);
        tick(&mut view, 0.1, FrameExecution::UpdateOnly);
        let animator = manual.world.get::<Animator3D>(manual_entity).unwrap();
        assert!(
            animator
                .graph_instance
                .runtime
                .pending_motion_queries
                .is_empty()
        );
        assert_eq!(query_countdown(&manual, manual_entity), 0);
        if query_countdown(&view, view_entity) == rate - 1 {
            view_queries += 1;
        }
    }
    assert_eq!(view_queries, 2);
}
