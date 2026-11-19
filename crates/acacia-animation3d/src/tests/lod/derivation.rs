use super::mirror::body_mirror;
use super::motion_database::{database, motion_match};
use super::retarget_goals::limbs;
use super::scene::{Scene, loaded_graph};
use super::*;
use crate::clip_source::ClipSource;
use crate::graph::node::{BlendEntry1D, BlendEntry2D, LookAtConfig};
use crate::{LodAsset, LodDependency, derive_lod_bones, lod_dependencies};

fn look_at(bone_chain: Vec<u16>) -> GraphNode {
    GraphNode::LookAt {
        input: 0,
        out: 0,
        state_offset: 0,
        config: LookAtConfig {
            chain_weights: vec![0.5; bone_chain.len()],
            bone_chain,
            target_param: 0,
            clamp_horizontal: 60.0,
            clamp_vertical: 45.0,
            speed: 10.0,
        },
    }
}

#[test]
fn derivation_ignores_bones_outside_the_skeleton() {
    let skeleton = skeleton();
    let id = AssetId::new();
    let mut graph = graph(id, AssetId::new());
    graph.nodes.insert(1, look_at(vec![99, 2]));
    // Level 1 requires the head; the look-at adds the unused bone.
    let bones = derive_lod_bones(id, &skeleton, &graph, 1, &[], &[70]);
    assert_eq!(bones, [0, 1, 2, 3]);
    let binding = AnimationPoseBinding::compile(id, &skeleton, &graph, 1, &[], &[70]).unwrap();
    assert_eq!(binding.bones, bones);
}

#[test]
fn level_zero_and_skeletons_without_levels_keep_every_bone() {
    let mut skeleton = skeleton();
    let id = AssetId::new();
    let plain = graph(id, AssetId::new());
    // Nothing to derive: the level is what the skeleton authors.
    assert_eq!(
        derive_lod_bones(id, &skeleton, &plain, 1, &[], &[]),
        [0, 1, 3]
    );
    let mut graph = plain.clone();
    graph.nodes.insert(1, look_at(vec![4]));
    assert_eq!(
        derive_lod_bones(id, &skeleton, &graph, 0, &[], &[]),
        [0, 1, 2, 3, 4]
    );
    skeleton.bone_lods.clear();
    assert_eq!(
        derive_lod_bones(id, &skeleton, &graph, 1, &[], &[4]),
        [0, 1, 2, 3, 4]
    );
}

#[test]
fn dependencies_are_listed_once_in_node_order() {
    let [clip, map, other_map, database, mirror] = [(); 5].map(|()| AssetId::new());
    let retargeted = |map| ClipSource::retargeted(clip, map);
    let mut graph = graph(AssetId::new(), clip);
    graph.nodes = vec![
        GraphNode::Mirror {
            input: 0,
            mirror_map_id: AssetId::NIL,
            out: 0,
        },
        GraphNode::SampleClip {
            clip: retargeted(map),
            cursor_offset: 0,
            speed_param: None,
            out: 0,
        },
        motion_match(database, 0),
        GraphNode::BlendSpace1D {
            entries: [map, other_map]
                .map(|map| BlendEntry1D {
                    position: 0.0,
                    clip: retargeted(map),
                    cursor_offset: 0,
                })
                .to_vec(),
            param: 0,
            sync: None,
            out: 0,
        },
        GraphNode::Mirror {
            input: 0,
            mirror_map_id: mirror,
            out: 0,
        },
        GraphNode::BlendSpace2D {
            entries: vec![BlendEntry2D {
                position: [0.0, 0.0],
                clip: retargeted(other_map),
                cursor_offset: 0,
            }],
            param_x: 0,
            param_y: 0,
            sync: None,
            out: 0,
        },
        motion_match(database, 0),
        GraphNode::Output { input: 0 },
    ];
    assert_eq!(
        lod_dependencies(&graph),
        [
            LodDependency::RetargetMap(map),
            LodDependency::MotionDatabase(database),
            LodDependency::RetargetMap(other_map),
            LodDependency::MirrorMapping(mirror),
        ]
    );
}

#[test]
fn retarget_goals_add_their_chains_only_for_the_skeleton_they_target() {
    let (source_id, target_id) = (AssetId::new(), AssetId::new());
    let (source, target, descriptor) = limbs(source_id, target_id);
    let map = descriptor.compile(&source, &target).unwrap();
    let assets = [LodAsset::RetargetMap(Arc::new(map))];
    let graph = graph(target_id, AssetId::new());
    let derive = |id, skeleton| derive_lod_bones(id, skeleton, &graph, 1, &assets, &[]);
    assert_eq!(derive(target_id, &target), [0, 1, 2, 3, 4]);
    assert_eq!(derive(AssetId::new(), &target), [0, 1]);
    let mut changed = target.clone();
    changed.rest_pose[5].translation = -Vec3::X;
    assert_eq!(derive(target_id, &changed), [0, 1]);
}

#[test]
fn databases_add_pose_bones_only_for_the_skeleton_they_were_baked_for() {
    let skeleton = body();
    let id = AssetId::new();
    let assets = [LodAsset::MotionDatabase(Arc::new(database(
        id,
        &skeleton,
        AssetId::new(),
        vec![8, 7],
    )))];
    let graph = graph(id, AssetId::new());
    let derive = |skeleton| derive_lod_bones(id, skeleton, &graph, 1, &assets, &[]);
    assert_eq!(derive(&skeleton), [0, 4, 5, 6, 7, 8, 9]);
    let mut renamed = skeleton.clone();
    renamed.bone_names[8] = "renamed".into();
    assert_eq!(derive(&renamed), [0, 9]);
}

#[test]
fn graph_records_are_released_with_their_bindings() {
    let skeleton = body();
    let id = AssetId::new();
    let mut scene = Scene::new(server(&skeleton, id));
    let clip =
        crate::test_assets::load(scene.server(), AssetId::new(), &animated_clip(id, 10, 0.0));
    let mapping = crate::test_assets::load(scene.server(), AssetId::new(), &body_mirror());
    let mut graph = graph(id, clip.id());
    graph.nodes.truncate(1);
    graph.nodes.extend([
        GraphNode::Mirror {
            input: 0,
            mirror_map_id: mapping.id(),
            out: 1,
        },
        GraphNode::Output { input: 1 },
    ]);
    let entity = scene.spawn(&loaded_graph(graph), id, 1);
    scene.run();
    let held = |scene: &Scene| {
        let cache = scene.app.world.resource::<AnimationEvaluationCache>();
        (cache.bindings.entries.len(), cache.bindings.graphs.len())
    };
    assert_eq!(held(&scene), (1, 1));
    assert!(scene.app.world.despawn(entity));
    scene.run();
    assert_eq!(held(&scene), (0, 0));
}
