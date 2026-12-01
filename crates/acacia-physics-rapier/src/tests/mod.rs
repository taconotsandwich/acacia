use acacia_core::Entity;

use crate::common::{entity_from_u64, entity_to_u64, max_toward, ordered_pair, pair_key};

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
    use acacia_core::{Entity, PhysicsEventPhase};
    use acacia_physics_core::PhysicsLiveEntities;
    use glam::Vec2;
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
            |a, b, phase, _, _, _| DummyCol(a, b, phase),
            |a, b, phase| (a, b, phase),
        );
        assert!(cols.iter().any(|ev| ev.2 == PhysicsEventPhase::Enter));

        cols.clear();
        core.step_pipeline(Vector::ZERO);
        core.collect_events(
            true,
            &mut cols,
            &mut trigs,
            |a, b, phase, _, _, _| DummyCol(a, b, phase),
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
    fn depenetrate_2d_engulfed_fallback() {
        let mut core = RapierCore::new();
        let floor = Entity::new(10, 1);
        let h = core.insert_body(floor, RigidBodyBuilder::fixed().build());
        core.insert_collider(floor, ColliderBuilder::cuboid(10.0, 10.0).build(), h);
        core.step_pipeline(Vector::ZERO);

        let push = core.depenetrate_bvh(
            &SharedShape::ball(0.25),
            &Pose::new(vec2_to_rapier(Vec2::new(0.0, 9.5)), 0.0),
            Vec2::new(0.0, 9.5),
            0.02,
            QueryFilter::default(),
        );
        assert!(
            push.y > 0.5,
            "expected upward push out of engulfed cuboid, got {push:?}"
        );
        assert_eq!(vec2_from_rapier(vec2_to_rapier(Vec2::ONE)), Vec2::ONE);
        let _ = pose_from_pos_angle(Vec2::ZERO, 0.0);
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
        let (_, tracked_cap, _, _) = core.scratch_capacities();
        assert!(tracked_cap >= 32);
        assert!(core.scratch_buffers_empty());
        for _ in 0..3 {
            core.cleanup_dead_live(&live, |_, _| {}, |_, _| {});
            assert_eq!(core.scratch_capacities().1, tracked_cap);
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
            |a, b, p, _, _, _| DummyCol(a, b, p),
            |a, b, p| (a, b, p),
        );
        let (_, _, col_cap, trig_cap) = core.scratch_capacities();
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
            |a, b, p, _, _, _| DummyCol(a, b, p),
            |a, b, p| (a, b, p),
        );
        assert_eq!(core.scratch_capacities().2, col_cap);
        assert_eq!(core.scratch_capacities().3, trig_cap);
        assert!(core.scratch_buffers_empty());
    }
}

#[cfg(feature = "3d")]
mod dim3_tests {
    use acacia_core::{Entity, PhysicsEventPhase};
    use glam::Vec3;
    use rapier3d::prelude::{ColliderBuilder, Pose, QueryFilter, RigidBodyBuilder, SharedShape, Vector};

    use crate::dim3::RapierCore;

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
            Vec3::new(0.0, 9.5, 0.0),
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
            |a, b, phase, _, _, _| (a, b, phase),
            |a, b, phase| (a, b, phase),
        );
        assert!(!cols.is_empty());

        let mut exits = Vec::new();
        core.cleanup_dead_with_alive([ea], |a, b| exits.push((a, b)), |_, _| {});
        assert!(core.has_body(ea));
        assert!(!core.has_body(eb));
        assert_eq!(exits.len(), 1);
        assert_eq!(PhysicsEventPhase::Exit, PhysicsEventPhase::Exit);
    }

    #[test]
    fn cleanup_dead_with_alive_and_collect_events_reuse_scratch_3d() {
        let mut core = RapierCore::new();
        let mut alive = Vec::new();
        for index in 0..32 {
            let e = Entity::new(index, 1);
            core.insert_body(e, RigidBodyBuilder::dynamic().gravity_scale(0.0).build());
            alive.push(e);
        }
        core.cleanup_dead_with_alive(alive.iter().copied(), |_, _| {}, |_, _| {});
        core.cleanup_dead_with_alive(alive.iter().copied(), |_, _| {}, |_, _| {});
        let (live_cap, tracked_cap, _, _) = core.scratch_capacities();
        assert!(live_cap >= 32);
        assert!(tracked_cap > 0);
        assert!(core.scratch_buffers_empty());

        core.cleanup_dead_with_alive(alive.iter().copied(), |_, _| {}, |_, _| {});
        assert_eq!(core.scratch_capacities().0, live_cap);
        assert_eq!(core.scratch_capacities().1, tracked_cap);
        assert!(core.scratch_buffers_empty());

        core.cleanup_dead_with_alive(alive.iter().copied().take(16), |_, _| {}, |_, _| {});
        assert_eq!(core.body_count(), 16);
        assert_eq!(core.scratch_capacities().0, live_cap);
        assert_eq!(core.scratch_capacities().1, tracked_cap);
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
            |a, b, p, _, _, _| (a, b, p),
            |a, b, p| (a, b, p),
        );
        let (_, _, col_cap, trig_cap) = core.scratch_capacities();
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
            |a, b, p, _, _, _| (a, b, p),
            |a, b, p| (a, b, p),
        );
        assert_eq!(core.scratch_capacities().2, col_cap);
        assert_eq!(core.scratch_capacities().3, trig_cap);
        assert!(core.scratch_buffers_empty());
    }
}
