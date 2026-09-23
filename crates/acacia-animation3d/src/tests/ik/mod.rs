use super::*;
use crate::pose::PoseBuffer;
use crate::skeleton::Skeleton;

/// Build a chain of `bones` joints along the Y axis, one unit apart, with
/// bone 0 at the origin.
fn make_chain_skeleton(bones: usize) -> (Skeleton, PoseBuffer) {
    let rest: Vec<BoneTransform> = (0..bones)
        .map(|bone| BoneTransform {
            translation: if bone == 0 { Vec3::ZERO } else { Vec3::Y },
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        })
        .collect();
    let skel = Skeleton::new(
        (0..bones).map(|bone| format!("Bone{bone}")).collect(),
        (0..bones as i16).map(|bone| bone - 1).collect(),
        rest.clone(),
        vec![Mat4::IDENTITY; bones],
    );
    let pose = PoseBuffer { transforms: rest };
    (skel, pose)
}

#[test]
fn test_two_bone_ik_at_rest() {
    let (skel, mut pose) = make_chain_skeleton(3);
    let orig = pose.transforms.clone();

    // Target is already at the tip position (0, 2, 0).
    solve_two_bone_ik(
        &skel,
        &mut pose,
        0,
        1,
        2,
        Vec3::new(0.0, 2.0, 0.0),
        Vec3::new(0.0, 1.0, 1.0),
        1.0,
    );

    // Rotations should be (approximately) unchanged.
    for (i, orig_t) in orig.iter().enumerate().take(2) {
        let dot = pose.transforms[i].rotation.dot(orig_t.rotation).abs();
        assert!(
            dot > 0.99,
            "bone {i} rotation changed unexpectedly: dot = {dot}"
        );
    }
}

#[test]
fn test_two_bone_ik_reach_clamp() {
    let (skel, mut pose) = make_chain_skeleton(3);

    // Target far beyond max reach (upper=1, lower=1, max=2).
    solve_two_bone_ik(
        &skel,
        &mut pose,
        0,
        1,
        2,
        Vec3::new(0.0, 100.0, 0.0),
        Vec3::new(0.0, 1.0, 1.0),
        1.0,
    );

    // After solving, tip should be near max reach distance from root.
    let model = compute_model_transforms(&skel, &pose);
    let root_pos = position_from_mat4(&model[0]);
    let tip_pos = position_from_mat4(&model[2]);
    let dist = (tip_pos - root_pos).length();

    assert!(dist > 1.8, "tip should be near max reach (2.0), got {dist}");
}

#[test]
fn test_ccd_converges() {
    let (skel, mut pose) = make_chain_skeleton(3);
    let target = Vec3::new(1.0, 1.0, 0.0);

    solve_ccd_ik(&skel, &mut pose, &[0, 1, 2], target, None, 20, 0.01, 1.0);

    let model = compute_model_transforms(&skel, &pose);
    let tip_pos = position_from_mat4(&model[2]);
    let error = (tip_pos - target).length();

    assert!(
        error < 0.1,
        "CCD should converge near target, got error = {error}"
    );
}

#[test]
fn test_fabrik_converges() {
    let (skel, mut pose) = make_chain_skeleton(3);
    let target = Vec3::new(1.0, 1.0, 0.0);

    solve_fabrik(&skel, &mut pose, &[0, 1, 2], target, None, 20, 0.01, 1.0);

    let model = compute_model_transforms(&skel, &pose);
    let tip_pos = position_from_mat4(&model[2]);
    let error = (tip_pos - target).length();

    assert!(
        error < 0.1,
        "FABRIK should converge near target, got error = {error}"
    );
}

type ChainSolver = fn(&Skeleton, &mut PoseBuffer, &[u16], Vec3, Option<Vec3>, u8, f32, f32);

const CHAIN: [u16; 4] = [0, 1, 2, 3];
const TOLERANCE: f32 = 0.001;
/// Reached by bending only the third joint.
const BENT_TARGET: Vec3 = Vec3::new(1.0, 2.0, 0.0);

fn solve_chain(solve: ChainSolver, target: Vec3, pole: Option<Vec3>) -> Vec<Vec3> {
    let (skel, mut pose) = make_chain_skeleton(CHAIN.len());
    solve(&skel, &mut pose, &CHAIN, target, pole, 20, TOLERANCE, 1.0);
    compute_model_transforms(&skel, &pose)
        .iter()
        .map(position_from_mat4)
        .collect()
}

/// Unit direction from the root-to-end axis of `joints` to `point`.
fn off_axis(joints: &[Vec3], point: Vec3) -> Vec3 {
    let axis = (joints[CHAIN.len() - 1] - joints[0]).normalize();
    let offset = point - joints[0];
    (offset - axis * offset.dot(axis)).normalize()
}

fn transform_bits(transforms: &[BoneTransform]) -> Vec<u32> {
    transforms
        .iter()
        .flat_map(|transform| {
            transform
                .translation
                .to_array()
                .into_iter()
                .chain(transform.rotation.to_array())
                .chain(transform.scale.to_array())
        })
        .map(f32::to_bits)
        .collect()
}

#[test]
fn chain_solvers_without_a_pole_keep_their_previous_output_bit_for_bit() {
    // Captured before chain poles existed. The axis-aligned target keeps the
    // result independent of glam's SIMD backend.
    let bent = Quat::from_xyzw(
        0.0,
        0.0,
        f32::from_bits(0xbf35_04f2),
        f32::from_bits(0x3f35_04f3),
    );
    for (name, solve) in [
        ("CCD", solve_ccd_ik as ChainSolver),
        ("FABRIK", solve_fabrik),
    ] {
        let (skel, mut pose) = make_chain_skeleton(CHAIN.len());
        let mut expected = pose.transforms.clone();
        expected[2].rotation = bent;

        solve(
            &skel,
            &mut pose,
            &CHAIN,
            BENT_TARGET,
            None,
            20,
            TOLERANCE,
            1.0,
        );

        assert_eq!(
            transform_bits(&pose.transforms),
            transform_bits(&expected),
            "{name}"
        );
    }
}

#[test]
fn chain_pole_turns_interior_joints_to_its_side_and_keeps_the_end() {
    let cases = [
        ("CCD", solve_ccd_ik as ChainSolver, BENT_TARGET),
        ("CCD", solve_ccd_ik, Vec3::new(1.2, 1.4, 0.3)),
        ("FABRIK", solve_fabrik, BENT_TARGET),
    ];
    for (name, solve, target) in cases {
        let free = solve_chain(solve, target, None);
        let axis = (free[CHAIN.len() - 1] - free[0]).normalize();
        let bend = off_axis(&free, free[1]);
        let across = axis.cross(bend);

        for side in [bend, -bend, across, -across] {
            let pole = free[0] + axis + side * 2.0;
            let joints = solve_chain(solve, target, Some(pole));

            let end = joints[CHAIN.len() - 1];
            assert!(
                (end - target).length() < TOLERANCE,
                "{name} {target} {side}: end {end}"
            );
            for (joint, position) in joints.iter().enumerate().take(CHAIN.len() - 1).skip(1) {
                let facing = off_axis(&joints, *position).dot(side);
                assert!(
                    facing > 0.999,
                    "{name} {target} {side}: joint {joint} faces {facing}"
                );
            }
        }
    }
}
