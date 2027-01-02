//! A pair none of whose bodies can be moving sends no Stay, and still its
//! Enter and Exit. One scene, expanded over both dimensions: a crate that
//! lands on a fixed floor inside a trigger zone that has no body.

macro_rules! resting_pair_tests {
    ($dim:ident, $rapier:ident, $at:expr, $cuboid:expr) => {
        mod $dim {
            use acacia_core::engine::EntityBits;
            use acacia_core::{Entity, PhysicsEventPhase};
            use $rapier::prelude::{ColliderBuilder, RigidBodyBuilder, Vector};

            use crate::$dim::RapierCore;

            type Pair = (Entity, Entity, PhysicsEventPhase);

            const STEP_LIMIT: usize = 600;

            fn floor() -> Entity {
                Entity::new(1, 1)
            }

            fn crate_body() -> Entity {
                Entity::new(2, 1)
            }

            fn zone() -> Entity {
                Entity::new(3, 1)
            }

            fn probe() -> Entity {
                Entity::new(4, 1)
            }

            fn at(x: f32, y: f32) -> Vector {
                ($at)(x, y)
            }

            fn cuboid(half_width: f32, half_height: f32) -> ColliderBuilder {
                ($cuboid)(half_width, half_height)
            }

            /// The crate stands on the floor, whose top is at y = 0, and
            /// reaches into the zone on its left.
            fn scene() -> RapierCore {
                let mut core = RapierCore::new();
                let floor_body = core.insert_body(
                    floor(),
                    RigidBodyBuilder::fixed().translation(at(0.0, -1.0)).build(),
                );
                core.insert_collider(floor(), cuboid(10.0, 1.0).build(), floor_body);
                let body = core.insert_body(
                    crate_body(),
                    RigidBodyBuilder::dynamic().translation(at(0.0, 0.5)).build(),
                );
                core.insert_collider(crate_body(), cuboid(0.5, 0.5).build(), body);
                core.insert_collider_standalone(
                    zone(),
                    cuboid(0.3, 0.3).sensor(true).translation(at(-0.4, 0.5)).build(),
                );
                core
            }

            /// One step under gravity: its collision and its trigger events.
            fn step(core: &mut RapierCore) -> (Vec<Pair>, Vec<Pair>) {
                let (mut collisions, mut triggers) = (Vec::new(), Vec::new());
                core.step_pipeline(at(0.0, -9.81));
                core.collect_events(
                    true,
                    &mut collisions,
                    &mut triggers,
                    |a, b, phase, _, _, _, _| (a, b, phase),
                    |a, b, phase| (a, b, phase),
                );
                (collisions, triggers)
            }

            fn asleep(core: &RapierCore) -> bool {
                core.is_sleeping(crate_body()) == Some(true)
            }

            /// The scene after the crate fell asleep on the floor.
            fn resting_scene() -> RapierCore {
                let mut core = scene();
                for _ in 0..STEP_LIMIT {
                    step(&mut core);
                    if asleep(&core) {
                        return core;
                    }
                }
                panic!("the crate never fell asleep");
            }

            #[test]
            fn a_pair_that_falls_asleep_stops_sending_stay() {
                let mut core = scene();
                let (collisions, triggers) = step(&mut core);
                assert_eq!(collisions, [(floor(), crate_body(), PhysicsEventPhase::Enter)]);
                assert_eq!(triggers, [(crate_body(), zone(), PhysicsEventPhase::Enter)]);

                let mut awake_steps = 0;
                while !asleep(&core) {
                    assert!(awake_steps < STEP_LIMIT, "the crate never fell asleep");
                    let (collisions, triggers) = step(&mut core);
                    if asleep(&core) {
                        assert_eq!(
                            collisions,
                            [],
                            "the step that put the crate to sleep sends no Stay"
                        );
                        assert_eq!(triggers, [], "the step that put the crate to sleep sends no Stay");
                    } else {
                        assert_eq!(collisions, [(floor(), crate_body(), PhysicsEventPhase::Stay)]);
                        assert_eq!(triggers, [(crate_body(), zone(), PhysicsEventPhase::Stay)]);
                        awake_steps += 1;
                    }
                }
                assert!(awake_steps > 0, "an awake crate on a fixed floor keeps its Stay");

                for _ in 0..5 {
                    let (collisions, triggers) = step(&mut core);
                    assert_eq!(
                        collisions,
                        [],
                        "a sleeping crate on a fixed floor sends no collision event"
                    );
                    assert_eq!(
                        triggers,
                        [],
                        "a sleeping crate in a zone without a body sends no trigger event"
                    );
                }
                assert_eq!(
                    core.active_collisions.len(),
                    1,
                    "the sleeping pair is still touching"
                );
                assert_eq!(
                    core.active_triggers.len(),
                    1,
                    "the sleeping pair is still overlapping"
                );
            }

            #[test]
            fn a_woken_pair_sends_stay_again_and_no_second_enter() {
                let mut core = resting_scene();
                step(&mut core);

                core.wake_up(crate_body());
                let (collisions, triggers) = step(&mut core);

                assert_eq!(collisions, [(floor(), crate_body(), PhysicsEventPhase::Stay)]);
                assert_eq!(triggers, [(crate_body(), zone(), PhysicsEventPhase::Stay)]);
            }

            #[test]
            fn a_sleeping_pair_sends_exit_when_its_body_is_removed() {
                let mut core = resting_scene();
                step(&mut core);

                let (mut collision_exits, mut trigger_exits) = (Vec::new(), Vec::new());
                core.remove_body(
                    crate_body(),
                    true,
                    |a, b| collision_exits.push((a, b)),
                    |a, b| trigger_exits.push((a, b)),
                );

                assert_eq!(collision_exits, [(floor(), crate_body())]);
                assert_eq!(trigger_exits, [(crate_body(), zone())]);
                assert_eq!(step(&mut core), (vec![], vec![]), "the removal ended both pairs");
            }

            #[test]
            fn a_sleeping_pair_sends_exit_when_its_collider_is_removed() {
                let mut core = resting_scene();
                step(&mut core);

                core.remove_collider(zone());
                let (collisions, triggers) = step(&mut core);

                assert_eq!(triggers, [(crate_body(), zone(), PhysicsEventPhase::Exit)]);
                assert_eq!(collisions, [], "the crate sleeps on");
                assert_eq!(step(&mut core), (vec![], vec![]), "an Exit is sent once");
            }

            #[test]
            fn a_pair_with_one_awake_body_keeps_stay() {
                let mut core = resting_scene();
                let body = core.insert_body(
                    probe(),
                    RigidBodyBuilder::kinematic_velocity_based()
                        .translation(at(0.4, 0.5))
                        .linvel(at(0.01, 0.0))
                        .build(),
                );
                core.insert_collider(probe(), cuboid(0.2, 0.2).sensor(true).build(), body);

                let (collisions, triggers) = step(&mut core);
                assert_eq!(collisions, []);
                assert_eq!(triggers, [(crate_body(), probe(), PhysicsEventPhase::Enter)]);

                for _ in 0..5 {
                    let (collisions, triggers) = step(&mut core);
                    assert!(asleep(&core), "a trigger wakes nothing");
                    assert_eq!(
                        core.is_sleeping(probe()),
                        Some(false),
                        "a moving kinematic body is awake"
                    );
                    assert_eq!(collisions, [], "the crate still sleeps on the floor");
                    assert_eq!(
                        triggers,
                        [(crate_body(), probe(), PhysicsEventPhase::Stay)],
                        "the awake probe keeps the Stay of its pair, the zone's pair stays silent"
                    );
                }
            }
        }
    };
}

#[cfg(feature = "2d")]
resting_pair_tests!(
    dim2,
    rapier2d,
    |x: f32, y: f32| Vector::new(x, y),
    |half_width: f32, half_height: f32| ColliderBuilder::cuboid(half_width, half_height)
);

#[cfg(feature = "3d")]
resting_pair_tests!(
    dim3,
    rapier3d,
    |x: f32, y: f32| Vector::new(x, y, 0.0),
    |half_width: f32, half_height: f32| ColliderBuilder::cuboid(half_width, half_height, half_width)
);
