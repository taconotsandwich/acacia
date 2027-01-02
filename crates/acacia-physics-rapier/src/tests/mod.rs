use acacia_core::Entity;
use acacia_core::engine::EntityBits;

use crate::common::{entity_from_u64, entity_to_u64, max_toward, ordered_pair, pair_key};

#[cfg(any(feature = "2d", feature = "3d"))]
mod resting_pairs;

#[test]
fn entity_u64_and_pair_key_helpers() {
    let a = Entity::new(12, 3);
    let b = Entity::new(5, 7);
    assert_eq!(entity_from_u64(entity_to_u64(a)), a);
    assert_eq!(pair_key(a, b), pair_key(b, a));
    let (first, second) = ordered_pair(a, b);
    assert!(entity_to_u64(first) <= entity_to_u64(second));
}

#[test]
fn max_toward_selects_larger_magnitude() {
    assert_eq!(max_toward(-0.5, 0.2), -0.5);
    assert_eq!(max_toward(0.2, -0.5), -0.5);
    assert_eq!(max_toward(0.5, -0.5), 0.5);
}

#[cfg(feature = "2d")]
mod dim2_tests {
    use acacia_core::engine::EntityBits;
    use acacia_core::{Entity, PhysicsEventPhase, Vector2};
    use acacia_physics_core::PhysicsLiveEntities;
    use rapier2d::prelude::{ColliderBuilder, Pose, QueryFilter, RigidBodyBuilder, SharedShape, Vector};

    use crate::dim2::{RapierCore, pose_from_pos_angle, vec2_from_rapier, vec2_to_rapier};

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    struct DummyCol(Entity, Entity, PhysicsEventPhase);

    #[test]
    fn core_2d_events_exit_on_remove_and_cleanup() {
        let mut core = RapierCore::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);
        let ha = core.insert_body(ea, RigidBodyBuilder::dynamic().gravity_scale(0.0).build());
        let hb = core.insert_body(eb, RigidBodyBuilder::fixed().translation(Vector::new(0.5, 0.0)).build());
        core.insert_collider(ea, ColliderBuilder::ball(1.0).build(), ha);
        core.insert_collider(eb, ColliderBuilder::ball(1.0).build(), hb);

        let mut cols = Vec::new();
        let mut trigs = Vec::new();
        core.step_pipeline(Vector::ZERO);
        core.collect_events(
            true,
            &mut cols,
            &mut trigs,
            |a, b, phase, _, _, _, _| DummyCol(a, b, phase),
            |a, b, phase| (a, b, phase),
        );
        assert!(cols.iter().any(|ev| ev.2 == PhysicsEventPhase::Enter));

        cols.clear();
        core.step_pipeline(Vector::ZERO);
        core.collect_events(
            true,
            &mut cols,
            &mut trigs,
            |a, b, phase, _, _, _, _| DummyCol(a, b, phase),
            |a, b, phase| (a, b, phase),
        );
        assert!(cols.iter().any(|ev| ev.2 == PhysicsEventPhase::Stay));

        let mut exits = Vec::new();
        core.remove_body(ea, true, |a, b| exits.push((a, b)), |_, _| {});
        assert_eq!(exits.len(), 1);
        assert!(!core.has_body(ea));

        let mut live = PhysicsLiveEntities::default();
        live.bodies.insert(eb);
        core.cleanup_dead_live(&live, |_, _| {}, |_, _| {});
        assert!(core.has_body(eb));
    }

    #[test]
    fn a_force_and_a_torque_act_for_one_step_2d() {
        let mut core = RapierCore::new();
        let pushed = Entity::new(1, 1);
        let handle = core.insert_body(pushed, RigidBodyBuilder::dynamic().gravity_scale(0.0).build());
        core.insert_collider(pushed, ColliderBuilder::ball(0.5).build(), handle);
        let body = core.body_mut(pushed).expect("the body was inserted");
        body.add_force(Vector::new(60.0, 0.0), true);
        body.add_torque(6.0, true);

        core.step_pipeline(Vector::ZERO);
        let body = core.body(pushed).expect("the body was inserted");
        let (velocity, spin) = (body.linvel(), body.angvel());
        assert!(
            velocity.x > 0.0 && spin > 0.0,
            "the step pushes and turns the body, got {velocity:?} and {spin}"
        );
        assert_eq!(
            (body.user_force(), body.user_torque()),
            (Vector::ZERO, 0.0),
            "the step leaves no force or torque on the body"
        );

        core.step_pipeline(Vector::ZERO);
        let body = core.body(pushed).expect("the body was inserted");
        assert_eq!(
            (body.linvel(), body.angvel()),
            (velocity, spin),
            "nothing pushes or turns the body through the second step"
        );
    }

    #[test]
    fn depenetrate_2d_engulfed_fallback() {
        let mut core = RapierCore::new();
        let floor = Entity::new(10, 1);
        let h = core.insert_body(floor, RigidBodyBuilder::fixed().build());
        core.insert_collider(floor, ColliderBuilder::cuboid(10.0, 10.0).build(), h);
        core.step_pipeline(Vector::ZERO);

        let push = core.depenetrate_bvh(
            &SharedShape::ball(0.25),
            &Pose::new(vec2_to_rapier(Vector2::new(0.0, 9.5)), 0.0),
            Vector2::new(0.0, 9.5),
            0.02,
            QueryFilter::default(),
        );
        assert!(
            push.y > 0.5,
            "expected upward push out of engulfed cuboid, got {push:?}"
        );
        assert_eq!(vec2_from_rapier(vec2_to_rapier(Vector2::ONE)), Vector2::ONE);
        let _ = pose_from_pos_angle(Vector2::ZERO, 0.0);
    }

    #[test]
    fn cleanup_dead_live_and_collect_events_reuse_scratch_2d() {
        let mut core = RapierCore::new();
        let mut live = PhysicsLiveEntities::default();
        for index in 0..32 {
            let e = Entity::new(index, 1);
            let h = core.insert_body(e, RigidBodyBuilder::fixed().build());
            core.insert_collider(e, ColliderBuilder::ball(0.25).build(), h);
            live.bodies.insert(e);
        }
        core.cleanup_dead_live(&live, |_, _| {}, |_, _| {});
        let (tracked_cap, _, _) = core.scratch_capacities();
        assert!(tracked_cap >= 32);
        assert!(core.scratch_buffers_empty());
        for _ in 0..3 {
            core.cleanup_dead_live(&live, |_, _| {}, |_, _| {});
            assert_eq!(core.scratch_capacities().0, tracked_cap);
            assert!(core.scratch_buffers_empty());
        }

        let ea = Entity::new(100, 1);
        let eb = Entity::new(101, 1);
        let ha = core.insert_body(ea, RigidBodyBuilder::dynamic().gravity_scale(0.0).build());
        let hb = core.insert_body(eb, RigidBodyBuilder::fixed().translation(Vector::new(0.5, 0.0)).build());
        core.insert_collider(ea, ColliderBuilder::ball(1.0).build(), ha);
        core.insert_collider(eb, ColliderBuilder::ball(1.0).build(), hb);

        let ta = Entity::new(102, 1);
        let tb = Entity::new(103, 1);
        let hta = core.insert_body(
            ta,
            RigidBodyBuilder::fixed().translation(Vector::new(10.0, 0.0)).build(),
        );
        let htb = core.insert_body(
            tb,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(10.0, 0.0))
                .build(),
        );
        core.insert_collider(ta, ColliderBuilder::cuboid(1.0, 1.0).sensor(true).build(), hta);
        core.insert_collider(tb, ColliderBuilder::ball(0.5).build(), htb);

        let (mut cols, mut trigs) = (Vec::new(), Vec::new());
        core.step_pipeline(Vector::ZERO);
        core.collect_events(
            true,
            &mut cols,
            &mut trigs,
            |a, b, p, _, _, _, _| DummyCol(a, b, p),
            |a, b, p| (a, b, p),
        );
        let (_, col_cap, trig_cap) = core.scratch_capacities();
        assert!(col_cap >= core.active_collisions.len());
        assert!(trig_cap >= core.active_triggers.len());
        assert!(core.scratch_buffers_empty());

        cols.clear();
        trigs.clear();
        core.step_pipeline(Vector::ZERO);
        core.collect_events(
            true,
            &mut cols,
            &mut trigs,
            |a, b, p, _, _, _, _| DummyCol(a, b, p),
            |a, b, p| (a, b, p),
        );
        assert_eq!(core.scratch_capacities().1, col_cap);
        assert_eq!(core.scratch_capacities().2, trig_cap);
        assert!(core.scratch_buffers_empty());
    }

    #[test]
    fn a_canonical_pair_reports_the_relative_velocity_in_its_own_order() {
        let first = Entity::new(1, 1);
        let second = Entity::new(2, 1);
        // Insert the colliders in both orders, so the narrow phase pairs them
        // both ways round while the canonical pair always names `first` first.
        for second_inserted_first in [false, true] {
            let mut core = RapierCore::new();
            let order = if second_inserted_first {
                [second, first]
            } else {
                [first, second]
            };
            for entity in order {
                let (x, velocity) = if entity == first { (0.0, -1.0) } else { (0.5, 3.0) };
                let body = RigidBodyBuilder::dynamic()
                    .gravity_scale(0.0)
                    .translation(Vector::new(x, 0.0))
                    .linvel(Vector::new(velocity, 0.0))
                    .build();
                let handle = core.insert_body(entity, body);
                core.insert_collider(entity, ColliderBuilder::ball(1.0).build(), handle);
            }

            core.step_pipeline(Vector::ZERO);
            let (mut cols, mut trigs) = (Vec::new(), Vec::new());
            core.collect_events(
                true,
                &mut cols,
                &mut trigs,
                |a, b, _, _, _, _, relative_velocity| (a, b, relative_velocity),
                |a, b, p| (a, b, p),
            );

            assert_eq!(
                cols,
                vec![(first, second, Vector2::new(4.0, 0.0))],
                "`second` moves at 3 and `first` at -1, inserted second first: {second_inserted_first}"
            );
        }
    }

    #[test]
    fn depenetrate_bvh_resolves_shallow_overlap_and_skips_resting_gap_2d() {
        let mut core = RapierCore::new();
        let floor = Entity::new(1, 1);
        let h = core.insert_body(
            floor,
            RigidBodyBuilder::fixed().translation(Vector::new(0.0, -1.0)).build(),
        );
        core.insert_collider(floor, ColliderBuilder::cuboid(10.0, 1.0).build(), h);
        core.step_pipeline(Vector::ZERO);

        let shape = SharedShape::capsule_y(0.5, 0.3);
        let rest_y = 0.8_f32;
        let skin = 0.02_f32;

        // Resting at skin gap: no push.
        let gap_push = core.depenetrate_bvh(
            &shape,
            &Pose::translation(0.0, rest_y + skin),
            Vector2::new(0.0, rest_y + skin),
            skin,
            QueryFilter::default(),
        );
        assert_eq!(gap_push, Vector2::ZERO, "resting at skin gap must not push");

        // Flush touching (zero penetration): no push.
        let flush_push = core.depenetrate_bvh(
            &shape,
            &Pose::translation(0.0, rest_y),
            Vector2::new(0.0, rest_y),
            skin,
            QueryFilter::default(),
        );
        assert_eq!(flush_push, Vector2::ZERO, "flush contact must not push");

        // Shallow overlaps (0 < p <= skin_width) push out to the skin gap.
        for pen in [0.0001_f32, 0.001, 0.01, skin] {
            let y = rest_y - pen;
            let push = core.depenetrate_bvh(
                &shape,
                &Pose::translation(0.0, y),
                Vector2::new(0.0, y),
                skin,
                QueryFilter::default(),
            );
            let expected = pen + skin;
            assert!(
                (push.y - expected).abs() < 1e-4 && push.x.abs() < 1e-4,
                "shallow 2D penetration {pen} expected push (0, {expected}), got {push:?}"
            );
        }

        // Rotated pose hitting the contact-manifold fallback transforms the local normal to world space.
        let horiz_capsule = SharedShape::capsule_x(0.5, 0.3);
        let rot_pose = pose_from_pos_angle(Vector2::new(0.0, rest_y - 0.001), core::f32::consts::FRAC_PI_2);
        let rot_push = core.depenetrate_bvh(
            &horiz_capsule,
            &rot_pose,
            Vector2::new(0.0, rest_y - 0.001),
            skin,
            QueryFilter::default(),
        );
        let expected_rot = 0.001 + skin;
        assert!(
            (rot_push.y - expected_rot).abs() < 1e-4 && rot_push.x.abs() < 1e-4,
            "rotated shallow 2D penetration expected push (0, {expected_rot}), got {rot_push:?}"
        );

        // Compound shape with a rotated subshape hitting the manifold fallback also transforms subshape normal.
        let compound = SharedShape::compound(vec![(
            pose_from_pos_angle(Vector2::ZERO, core::f32::consts::FRAC_PI_2),
            SharedShape::capsule_x(0.5, 0.3),
        )]);
        let compound_push = core.depenetrate_bvh(
            &compound,
            &Pose::translation(0.0, rest_y - 0.001),
            Vector2::new(0.0, rest_y - 0.001),
            skin,
            QueryFilter::default(),
        );
        assert!(
            (compound_push.y - expected_rot).abs() < 1e-4 && compound_push.x.abs() < 1e-4,
            "compound shallow 2D penetration expected push (0, {expected_rot}), got {compound_push:?}"
        );
    }
}

#[cfg(feature = "3d")]
mod dim3_tests {
    use acacia_core::engine::EntityBits;
    use acacia_core::{Entity, PhysicsEventPhase, Vector3};
    use acacia_physics_core::PhysicsLiveEntities;
    use rapier3d::prelude::{ColliderBuilder, FixedJoint, Pose, QueryFilter, RigidBodyBuilder, SharedShape, Vector};

    use crate::dim3::{RapierCore, isometry_to_rapier, vec3_from_rapier};

    #[test]
    fn removing_a_body_lets_its_joint_entities_go_with_its_joints() {
        let mut core = RapierCore::new();
        let (body_a, body_b, joint) = (Entity::new(1, 1), Entity::new(2, 1), Entity::new(3, 1));
        let ha = core.insert_body(body_a, RigidBodyBuilder::dynamic().build());
        let hb = core.insert_body(body_b, RigidBodyBuilder::fixed().build());
        core.insert_joint(joint, ha, hb, FixedJoint::new().data);

        core.remove_body(body_a, true, |_, _| {}, |_, _| {});

        assert_eq!(core.lookup_joint(joint), None);
        assert_eq!(core.joint_count(), 0);
    }

    #[test]
    fn cleanup_takes_out_the_joint_of_an_entity_that_is_no_longer_live() {
        let mut core = RapierCore::new();
        let (body_a, body_b) = (Entity::new(1, 1), Entity::new(2, 1));
        let (dead, kept) = (Entity::new(3, 1), Entity::new(4, 1));
        let ha = core.insert_body(body_a, RigidBodyBuilder::dynamic().build());
        let hb = core.insert_body(body_b, RigidBodyBuilder::fixed().build());
        core.insert_joint(dead, ha, hb, FixedJoint::new().data);
        core.insert_joint(kept, ha, hb, FixedJoint::new().data);

        let mut live = PhysicsLiveEntities::default();
        live.bodies.extend([body_a, body_b]);
        live.joints.insert(kept);
        core.cleanup_dead_live(&live, |_, _| {}, |_, _| {});

        assert_eq!(core.lookup_joint(dead), None);
        assert!(core.lookup_joint(kept).is_some());
        assert_eq!(core.joint_count(), 1);
        assert_eq!(core.body_count(), 2, "a live body keeps its place");
    }

    #[test]
    fn a_force_and_a_torque_act_for_one_step_3d() {
        let mut core = RapierCore::new();
        let pushed = Entity::new(1, 1);
        let handle = core.insert_body(pushed, RigidBodyBuilder::dynamic().gravity_scale(0.0).build());
        core.insert_collider(pushed, ColliderBuilder::ball(0.5).build(), handle);
        let body = core.body_mut(pushed).expect("the body was inserted");
        body.add_force(Vector::new(60.0, 0.0, 0.0), true);
        body.add_torque(Vector::new(0.0, 6.0, 0.0), true);

        core.step_pipeline(Vector::ZERO);
        let body = core.body(pushed).expect("the body was inserted");
        let (velocity, spin) = (body.linvel(), body.angvel());
        assert!(
            velocity.x > 0.0 && spin.y > 0.0,
            "the step pushes and turns the body, got {velocity:?} and {spin:?}"
        );
        assert_eq!(
            (body.user_force(), body.user_torque()),
            (Vector::ZERO, Vector::ZERO),
            "the step leaves no force or torque on the body"
        );

        core.step_pipeline(Vector::ZERO);
        let body = core.body(pushed).expect("the body was inserted");
        assert_eq!(
            body.linvel(),
            velocity,
            "nothing pushes the body through the second step"
        );
        // Rapier takes the spin through the world-space inertia in every step,
        // which rounds it; a torque that stayed would add all of `spin` again.
        assert!(
            (body.angvel() - spin).length() < spin.length() * 1.0e-5,
            "nothing turns the body through the second step: {spin:?} became {:?}",
            body.angvel()
        );
    }

    #[test]
    fn collision_relative_velocity_is_taken_as_the_step_begins() {
        let mut core = RapierCore::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);
        let ha = core.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .linvel(Vector::new(1.0, 0.0, 0.0))
                .build(),
        );
        let hb = core.insert_body(
            eb,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.5, 0.0, 0.0))
                .linvel(Vector::new(-2.0, 0.5, 0.0))
                .build(),
        );
        core.insert_collider(ea, ColliderBuilder::ball(1.0).build(), ha);
        core.insert_collider(eb, ColliderBuilder::ball(1.0).build(), hb);

        let mut trigs = Vec::new();
        for (phase, move_apart) in [(PhysicsEventPhase::Enter, false), (PhysicsEventPhase::Exit, true)] {
            if move_apart {
                core.body_mut(eb)
                    .expect("eb has a body")
                    .set_translation(Vector::new(10.0, 0.0, 0.0), true);
            }
            let velocity_a = vec3_from_rapier(core.body(ea).expect("ea has a body").linvel());
            let velocity_b = vec3_from_rapier(core.body(eb).expect("eb has a body").linvel());
            let velocity_of = |entity: Entity| if entity == ea { velocity_a } else { velocity_b };

            core.step_pipeline(Vector::ZERO);
            let mut cols = Vec::new();
            core.collect_events(
                false,
                &mut cols,
                &mut trigs,
                |a, b, phase, _, _, _, relative_velocity| (a, b, phase, relative_velocity),
                |a, b, p| (a, b, p),
            );

            let [(a, b, reported, relative_velocity)] = cols[..] else {
                panic!("one collision for the pair, got {cols:?}");
            };
            assert_eq!(reported, phase);
            assert_ne!(a, b);
            assert_eq!(
                relative_velocity,
                velocity_of(b) - velocity_of(a),
                "the second entity's velocity minus the first's, as the {phase:?} step began"
            );
        }
    }

    #[test]
    fn core_3d_cleanup_iter_and_depenetration() {
        let mut core = RapierCore::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);
        let ha = core.insert_body(ea, RigidBodyBuilder::fixed().build());
        core.insert_collider(ea, ColliderBuilder::cuboid(10.0, 10.0, 10.0).build(), ha);
        let hb = core.insert_body(eb, RigidBodyBuilder::dynamic().build());
        core.insert_collider(eb, ColliderBuilder::ball(0.5).build(), hb);
        core.step_pipeline(Vector::ZERO);

        let push = core.depenetrate_bvh(
            &SharedShape::ball(0.25),
            &Pose::translation(0.0, 9.5, 0.0),
            Vector3::new(0.0, 9.5, 0.0),
            0.02,
            QueryFilter::default(),
        );
        assert!(push.y > 0.5, "expected upward push, got {push:?}");

        let mut cols = Vec::new();
        let mut trigs = Vec::new();
        core.collect_events(
            false,
            &mut cols,
            &mut trigs,
            |a, b, phase, _, _, _, _| (a, b, phase),
            |a, b, phase| (a, b, phase),
        );
        assert!(!cols.is_empty());

        let mut exits = Vec::new();
        let mut live = PhysicsLiveEntities::default();
        live.bodies.insert(ea);
        core.cleanup_dead_live(&live, |a, b| exits.push((a, b)), |_, _| {});
        assert!(core.has_body(ea));
        assert!(!core.has_body(eb));
        assert_eq!(exits.len(), 1);
        assert_eq!(PhysicsEventPhase::Exit, PhysicsEventPhase::Exit);
    }

    #[test]
    fn cleanup_dead_live_and_collect_events_reuse_scratch_3d() {
        let mut core = RapierCore::new();
        let mut live = PhysicsLiveEntities::default();
        for index in 0..32 {
            let e = Entity::new(index, 1);
            core.insert_body(e, RigidBodyBuilder::dynamic().gravity_scale(0.0).build());
            live.bodies.insert(e);
        }
        core.cleanup_dead_live(&live, |_, _| {}, |_, _| {});
        core.cleanup_dead_live(&live, |_, _| {}, |_, _| {});
        let (tracked_cap, _, _) = core.scratch_capacities();
        assert!(tracked_cap >= 32);
        assert!(core.scratch_buffers_empty());

        core.cleanup_dead_live(&live, |_, _| {}, |_, _| {});
        assert_eq!(core.scratch_capacities().0, tracked_cap);
        assert!(core.scratch_buffers_empty());

        live.bodies.retain(|entity| entity.index() < 16);
        core.cleanup_dead_live(&live, |_, _| {}, |_, _| {});
        assert_eq!(core.body_count(), 16);
        assert_eq!(core.scratch_capacities().0, tracked_cap);
        assert!(core.scratch_buffers_empty());

        let (ea, eb) = (Entity::new(200, 1), Entity::new(201, 1));
        let ha = core.insert_body(ea, RigidBodyBuilder::fixed().build());
        let hb = core.insert_body(
            eb,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.5, 0.0, 0.0))
                .build(),
        );
        core.insert_collider(ea, ColliderBuilder::ball(1.0).build(), ha);
        core.insert_collider(eb, ColliderBuilder::ball(1.0).build(), hb);

        let (ta, tb) = (Entity::new(202, 1), Entity::new(203, 1));
        let hta = core.insert_body(
            ta,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(10.0, 0.0, 0.0))
                .build(),
        );
        let htb = core.insert_body(
            tb,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(10.5, 0.0, 0.0))
                .build(),
        );
        core.insert_collider(ta, ColliderBuilder::ball(1.0).sensor(true).build(), hta);
        core.insert_collider(tb, ColliderBuilder::ball(1.0).sensor(true).build(), htb);

        let (mut cols, mut trigs) = (Vec::new(), Vec::new());
        core.step_pipeline(Vector::ZERO);
        core.collect_events(
            false,
            &mut cols,
            &mut trigs,
            |a, b, p, _, _, _, _| (a, b, p),
            |a, b, p| (a, b, p),
        );
        let (_, col_cap, trig_cap) = core.scratch_capacities();
        assert!(col_cap >= core.active_collisions.len());
        assert!(trig_cap >= core.active_triggers.len());
        assert!(core.scratch_buffers_empty());

        cols.clear();
        trigs.clear();
        core.step_pipeline(Vector::ZERO);
        core.collect_events(
            false,
            &mut cols,
            &mut trigs,
            |a, b, p, _, _, _, _| (a, b, p),
            |a, b, p| (a, b, p),
        );
        assert_eq!(core.scratch_capacities().1, col_cap);
        assert_eq!(core.scratch_capacities().2, trig_cap);
        assert!(core.scratch_buffers_empty());
    }

    #[test]
    fn depenetrate_bvh_resolves_shallow_overlap_and_skips_resting_gap_3d() {
        let mut core = RapierCore::new();
        let floor = Entity::new(1, 1);
        let h = core.insert_body(
            floor,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.0, -1.0, 0.0))
                .build(),
        );
        core.insert_collider(floor, ColliderBuilder::cuboid(10.0, 1.0, 10.0).build(), h);
        core.step_pipeline(Vector::ZERO);

        let shape = SharedShape::capsule_y(0.5, 0.3);
        let rest_y = 0.8_f32;
        let skin = 0.02_f32;

        // Resting at skin gap: no push.
        let gap_push = core.depenetrate_bvh(
            &shape,
            &Pose::translation(0.0, rest_y + skin, 0.0),
            Vector3::new(0.0, rest_y + skin, 0.0),
            skin,
            QueryFilter::default(),
        );
        assert_eq!(gap_push, Vector3::ZERO, "resting at skin gap must not push");

        // Flush touching (zero penetration): no push.
        let flush_push = core.depenetrate_bvh(
            &shape,
            &Pose::translation(0.0, rest_y, 0.0),
            Vector3::new(0.0, rest_y, 0.0),
            skin,
            QueryFilter::default(),
        );
        assert_eq!(flush_push, Vector3::ZERO, "flush contact must not push");

        // Shallow overlaps (0 < p <= skin_width) push out to the skin gap.
        for pen in [0.0001_f32, 0.001, 0.01, skin] {
            let y = rest_y - pen;
            let push = core.depenetrate_bvh(
                &shape,
                &Pose::translation(0.0, y, 0.0),
                Vector3::new(0.0, y, 0.0),
                skin,
                QueryFilter::default(),
            );
            let expected = pen + skin;
            assert!(
                (push.y - expected).abs() < 1e-4 && push.x.abs() < 1e-4 && push.z.abs() < 1e-4,
                "shallow 3D penetration {pen} expected push (0, {expected}, 0), got {push:?}"
            );
        }

        // Rotated pose hitting the contact-manifold fallback transforms the local normal to world space.
        let horiz_capsule = SharedShape::capsule_x(0.5, 0.3);
        let rot_pose = isometry_to_rapier(
            Vector3::new(0.0, rest_y - 0.001, 0.0),
            acacia_core::Quaternion::create_from_axis_angle(Vector3::UNIT_Z, core::f32::consts::FRAC_PI_2),
        );
        let rot_push = core.depenetrate_bvh(
            &horiz_capsule,
            &rot_pose,
            Vector3::new(0.0, rest_y - 0.001, 0.0),
            skin,
            QueryFilter::default(),
        );
        let expected_rot = 0.001 + skin;
        assert!(
            (rot_push.y - expected_rot).abs() < 1e-4 && rot_push.x.abs() < 1e-4 && rot_push.z.abs() < 1e-4,
            "rotated shallow 3D penetration expected push (0, {expected_rot}, 0), got {rot_push:?}"
        );
    }
}
