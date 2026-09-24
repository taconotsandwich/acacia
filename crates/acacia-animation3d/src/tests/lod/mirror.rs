use super::*;
use crate::graph::node::{MirrorAxis, MirrorMapping};

/// Twins across the [`body`] chains. Bone 8's twin 5 is only an ancestor of
/// 6, the twin of 2, and the pair is listed first.
pub(super) fn body_mirror() -> MirrorMapping {
    MirrorMapping {
        bone_pairs: vec![(8, 5), (1, 4), (2, 6), (3, 7)],
        center_bones: vec![0],
        mirror_axis: MirrorAxis::X,
    }
}

#[test]
fn mirror_twins_of_the_level_are_kept_with_their_ancestors_to_a_fixpoint() {
    let skeleton = Arc::new(body());
    let id = AssetId::new();
    let mut server = server(&skeleton, id);
    server.register_loader(crate::graph::node::MirrorMappingLoader);
    let clip = crate::test_assets::load(&mut server, AssetId::new(), &animated_clip(id, 10, 0.0));
    let mapping = crate::test_assets::load(&mut server, AssetId::new(), &body_mirror());
    let mut graph = graph(id, clip.id());
    graph.nodes = vec![
        GraphNode::SampleClip {
            clip: clip.id().into(),
            cursor_offset: 0,
            speed_param: None,
            out: 0,
        },
        GraphNode::Mirror {
            input: 0,
            mirror_map_id: mapping.id(),
            out: 1,
        },
        GraphNode::Output { input: 1 },
    ];
    let run = |lod| {
        let mut animator =
            Animator3D::new(AssetId::new(), graph.state_size, &graph.parameter_layout);
        animator.lod_level = lod;
        let mut scratch = AnimationEntityEvaluationScratch::default();
        let (pose, _) = evaluate(
            &skeleton,
            &graph,
            &mut animator,
            &mut scratch,
            Some(&server),
        );
        (pose, scratch)
    };
    let (full, _) = run(0);
    // Level 2 requires only the chain 1-2-3; each of its bones swaps with a
    // twin on the other chain.
    let (mirrored, scratch) = run(2);
    for bone in 0..9 {
        assert!(
            near(
                &mirrored.local_transforms[bone],
                &full.local_transforms[bone]
            ),
            "bone {bone}: {:?} at full detail, {:?} at level 2",
            full.local_transforms[bone],
            mirrored.local_transforms[bone]
        );
    }
    assert_eq!(mirrored.local_transforms[9], skeleton.rest_pose[9]);
    assert_eq!(bound_bones(&scratch), (0..9).collect::<Vec<_>>());
}
