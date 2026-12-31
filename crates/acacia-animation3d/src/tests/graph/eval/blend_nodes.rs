use super::*;
use crate::pose::PoseBuffer;

const ALPHA: f32 = 0.25;

fn pose(offset: f32) -> Vec<BoneTransform> {
    (0..3)
        .map(|bone| BoneTransform {
            translation: Vec3::new(offset + bone as f32, offset * 2.0, -offset),
            rotation: Quat::from_rotation_y(offset * 0.1 + bone as f32 * 0.2),
            scale: Vec3::splat(1.0 + offset * 0.01),
        })
        .collect()
}

/// Runs `node(out)` over an arena whose slots 0 and 1 hold two poses and returns its slots.
fn run(node: impl Fn(u8) -> GraphNode, out: u8) -> Vec<Vec<BoneTransform>> {
    let mut skeleton = make_skeleton(3);
    skeleton.rest_pose = pose(0.5);
    let ctx = make_ctx(&skeleton);
    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("alpha".into(), 0);
    let mut params = AnimationParameters::new(&layout);
    params.set_float(&layout, "alpha", ALPHA);
    let mut arena = PoseArena::new(3, 3);
    arena.slot_mut(0).transforms = pose(1.0);
    arena.slot_mut(1).transforms = pose(7.0);
    let nodes = [node(out), GraphNode::Output { input: out }];

    assert_eq!(evaluate(&nodes, &mut [], &params, &mut arena, &ctx), Some(out));

    (0..3).map(|slot| arena.slot(slot).transforms.clone()).collect()
}

fn blend(out: u8) -> GraphNode {
    GraphNode::Blend {
        a: 0,
        b: 1,
        alpha_param: 0,
        out,
    }
}

fn additive(out: u8) -> GraphNode {
    GraphNode::AdditiveBlend {
        base: 0,
        additive: 1,
        alpha_param: 0,
        out,
    }
}

#[test]
fn blend_fills_its_own_slot_and_leaves_both_inputs() {
    let mut expected = PoseBuffer::new(3);
    crate::blend::lerp_blend(
        &PoseBuffer { transforms: pose(1.0) },
        &PoseBuffer { transforms: pose(7.0) },
        ALPHA,
        &mut expected,
    );

    let slots = run(blend, 2);

    assert_eq!(slots, [pose(1.0), pose(7.0), expected.transforms]);
}

#[test]
fn blend_into_an_input_slot_reads_the_pose_the_slot_held() {
    let blended = run(blend, 2).remove(2);

    assert_eq!(
        run(blend, 0),
        [blended.clone(), pose(7.0), vec![BoneTransform::IDENTITY; 3]]
    );
    assert_eq!(run(blend, 1), [pose(1.0), blended, vec![BoneTransform::IDENTITY; 3]]);
}

#[test]
fn additive_blend_fills_its_own_slot_and_leaves_both_inputs() {
    let mut expected = PoseBuffer::new(3);
    crate::blend::additive_blend(
        &PoseBuffer { transforms: pose(1.0) },
        &PoseBuffer { transforms: pose(7.0) },
        &PoseBuffer { transforms: pose(0.5) },
        ALPHA,
        &mut expected,
    );

    let slots = run(additive, 2);

    assert_eq!(slots, [pose(1.0), pose(7.0), expected.transforms]);
}

#[test]
fn additive_blend_into_an_input_slot_reads_the_pose_the_slot_held() {
    let blended = run(additive, 2).remove(2);

    assert_eq!(
        run(additive, 0),
        [blended.clone(), pose(7.0), vec![BoneTransform::IDENTITY; 3]]
    );
    assert_eq!(run(additive, 1), [pose(1.0), blended, vec![BoneTransform::IDENTITY; 3]]);
}
