use super::scene::{Scene, loaded_graph};
use super::*;
use crate::graph::node::{DEFAULT_STEERING_HALF_LIFE, MotionMatchConfig};
use crate::motion_matching::database::MotionDatabase;
use crate::motion_matching::features::{FeatureWeights, MotionFeatureSchema};

/// A one-frame database of `clip` baked for `skeleton`, the asset `id`, that
/// matches the positions and velocities of `pose_bones`.
pub(super) fn database(
    id: AssetId,
    skeleton: &Skeleton,
    clip: AssetId,
    pose_bones: Vec<u16>,
) -> MotionDatabase {
    let schema = MotionFeatureSchema::new(
        id,
        skeleton,
        pose_bones,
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
    database
}

/// A motion-matching node over `database` that queries asynchronously every
/// frame, with its state at offset 0.
pub(super) fn motion_match(database: AssetId, out: u8) -> GraphNode {
    GraphNode::MotionMatch {
        db_id: database,
        state_offset: 0,
        out,
        config: MotionMatchConfig {
            pose_weight: 1.0,
            trajectory_weight: 1.0,
            query_rate: 1,
            inertialize_duration: 0.0,
            change_threshold: 0.0,
            async_queries: true,
            desired_velocity_param: None,
            desired_facing_param: None,
            steering_half_life: DEFAULT_STEERING_HALF_LIFE,
        },
    }
}

#[test]
fn motion_query_reads_database_pose_bones_the_level_omits() {
    let skeleton = body();
    let id = AssetId::new();
    let mut scene = Scene::new(server(&skeleton, id));
    let clip =
        crate::test_assets::load(scene.server(), AssetId::new(), &animated_clip(id, 10, 0.0));
    let database_id = AssetId::new();
    // Neither level 1 nor the first six bones hold the matched bones.
    crate::test_assets::load(
        scene.server(),
        database_id,
        &database(id, &skeleton, clip.id(), vec![8, 7]),
    );
    let mut graph = graph(id, clip.id());
    graph.nodes = vec![motion_match(database_id, 0), GraphNode::Output { input: 0 }];
    graph.state_size = 16;
    let graph = loaded_graph(graph);
    scene
        .app
        .world
        .resource_mut::<MotionMatchLodConfig>()
        .lod1_query_rate = 1;
    let full = scene.spawn(&graph, id, 0);
    let lod = scene.spawn(&graph, id, 1);
    // The second query encodes the pose the first frame sampled.
    scene.run();
    scene.run();
    let query = |entity| {
        let animator = scene.app.world.get::<Animator3D>(entity).unwrap();
        animator.graph_instance.runtime.pending_motion_queries[&0]
            .query
            .clone()
    };
    let (expected, query) = (query(full), query(lod));
    assert_eq!(query.len(), expected.len());
    assert!(
        expected
            .iter()
            .zip(&query)
            .all(|(expected, found)| (expected - found).abs() <= 1e-6),
        "full detail queried {expected:?}, level 1 queried {query:?}"
    );
    assert_eq!(scene.bones(lod), [0, 4, 5, 6, 7, 8, 9]);
}
