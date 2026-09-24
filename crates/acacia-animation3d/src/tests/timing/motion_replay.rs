use super::*;
use crate::components::AnimatorState;
use crate::graph::node::{DEFAULT_STEERING_HALF_LIFE, MotionMatchConfig};
use crate::motion_matching::database::MotionDatabase;
use crate::motion_matching::features::{FeatureWeights, MotionFeatureSchema};

/// A fixed-step scene whose graph is one asynchronous motion-matching node over
/// a one-frame database baked for the scene's skeleton. Returns the database
/// dimension as well.
pub(super) fn motion_scene() -> (App, Entity, usize) {
    let (mut app, entity) = scene(AnimationUpdateMode::Fixed);
    let mut graph = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .graph
        .get()
        .unwrap()
        .as_ref()
        .clone();
    let clip = graph.clip_references[0];
    let skeleton = app
        .world
        .get::<SkeletonRef>(entity)
        .unwrap()
        .skeleton
        .get()
        .unwrap();
    let schema = MotionFeatureSchema::new(
        graph.skeleton_id,
        &skeleton,
        vec![0],
        vec![0.5],
        FeatureWeights::default(),
    )
    .unwrap();
    let dimension = schema.dimension();
    let mut database = MotionDatabase::new(schema, 30.0);
    database.clips = vec![clip.into()];
    database.features = vec![0.0; dimension];
    database.clip_indices = vec![0];
    database.clip_times = vec![0.5];
    database.tags = vec![0];
    database.frame_count = 1;
    let database_id = AssetId::new();
    crate::test_assets::load(
        app.world.resource_mut::<AssetServer>(),
        database_id,
        &database,
    );
    graph.nodes = vec![
        GraphNode::MotionMatch {
            db_id: database_id,
            state_offset: 0,
            out: 0,
            config: MotionMatchConfig {
                pose_weight: 1.0,
                trajectory_weight: 1.0,
                query_rate: 3,
                inertialize_duration: 0.2,
                change_threshold: 0.0,
                async_queries: true,
                desired_velocity_param: None,
                desired_facing_param: None,
                steering_half_life: DEFAULT_STEERING_HALF_LIFE,
            },
        },
        GraphNode::Output { input: 0 },
    ];
    graph.state_size = 16;
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_graph_handle(loaded(graph));
    app.world
        .resource_mut::<MotionMatchLodConfig>()
        .lod0_query_rate = 3;
    (app, entity, dimension)
}

#[test]
fn pending_motion_query_replays_at_the_same_tick_without_its_worker() {
    let (mut app, entity, _) = motion_scene();
    let query_cursor = |app: &App| {
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        f32::from_le_bytes(animator.graph_instance.state[2..6].try_into().unwrap())
    };
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    close(query_cursor(&app), 0.1);
    assert_eq!(
        app.world
            .get::<Animator3D>(entity)
            .unwrap()
            .graph_instance
            .runtime
            .pending_motion_queries
            .len(),
        1
    );
    let saved = AnimationSnapshot::capture(&app.world, entity).unwrap();
    let mut saved = AnimationSnapshot::from_bytes(&saved.to_bytes().unwrap()).unwrap();
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    close(query_cursor(&app), 0.2);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    close(query_cursor(&app), 0.3);
    let mut expected = Vec::new();
    for _ in 0..8 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        expected.push(
            AnimationSnapshot::capture(&app.world, entity)
                .unwrap()
                .to_bytes()
                .unwrap(),
        );
    }
    saved.restore(&mut app.world).unwrap();
    for _ in 0..2 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    }
    for expected in expected {
        // Destroy every worker result. The saved simulation input must produce
        // the exact same pose, counters, tag tracker and next pending request.
        app.world.resource::<MotionMatchAsyncQueries>().clear();
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        assert_eq!(
            AnimationSnapshot::capture(&app.world, entity)
                .unwrap()
                .to_bytes()
                .unwrap(),
            expected
        );
    }
}

#[test]
fn pending_motion_query_round_trips_through_animator_state() {
    let (mut app, entity, dimension) = motion_scene();
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let (pending, bytes) = {
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        (
            animator.graph_instance.runtime.pending_motion_queries[&0].clone(),
            animator.capture_state().unwrap().to_bytes().unwrap(),
        )
    };
    assert_eq!(pending.query.len(), dimension);

    let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    animator
        .graph_instance
        .runtime
        .pending_motion_queries
        .clear();
    animator
        .restore_state(&AnimatorState::from_bytes(&bytes).unwrap())
        .unwrap();
    let restored = &animator.graph_instance.runtime.pending_motion_queries[&0];
    assert_eq!(restored.database_id, pending.database_id);
    assert_eq!(restored.query, pending.query);

    animator
        .graph_instance
        .runtime
        .pending_motion_queries
        .get_mut(&0)
        .unwrap()
        .query[0] = f32::NAN;
    assert!(animator.capture_state().is_err());
}
