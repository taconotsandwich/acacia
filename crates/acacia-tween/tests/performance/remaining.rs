use super::*;
use acacia_ecs::hierarchy::Parent;

#[test]
#[ignore = "Explicit performance run; emit measurements outside Git"]
fn remaining_costs() {
    for count in [64, 256, 1024] {
        for builder in [false, true] {
            report(
                &format!(
                    "native.construct.{}.{}",
                    if builder { "builder" } else { "clip" },
                    count
                ),
                || (TweenClip::delay(0.01).unwrap(), None),
                |(child, result)| {
                    *result = Some(if builder {
                        let mut sequence = TweenSequence::create();
                        for _ in 0..count {
                            sequence.append(child.clone()).unwrap();
                        }
                        sequence.to_clip().unwrap()
                    } else {
                        let mut clip = TweenClip::sequence();
                        for _ in 0..count {
                            clip = clip.append(child.clone()).unwrap();
                        }
                        clip
                    });
                },
            );
        }
    }
    for count in [256, 2048] {
        report(
            &format!("native.maintenance.{count}"),
            || {
                let (mut world, _) = world();
                for index in 0..count {
                    let entity = entity(&mut world);
                    let settings = TweenSettings {
                        clock: if index % 2 == 0 {
                            TweenClock::Manual
                        } else {
                            TweenClock::GAME
                        },
                        ..Default::default()
                    };
                    acacia_tween::engine::handle_pause(
                        &acacia_tween::engine::clip_play(&movement(entity, settings), &mut world).unwrap(),
                        &mut world,
                    )
                    .unwrap();
                }
                world
            },
            |world| TweenPlugin::advance_manual(world, 0.01).unwrap(),
        );
        report(
            &format!("native.write-failures.{count}"),
            || {
                let (mut world, parent) = world();
                world.register_component::<Parent>("Parent");
                acacia_tween::engine::clip_play(
                    &TweenClip::to(
                        TweenTarget::local_scale_3d(parent).unwrap(),
                        Vector3::ZERO,
                        1.,
                        Default::default(),
                    )
                    .unwrap(),
                    &mut world,
                )
                .unwrap();
                for _ in 0..count {
                    let child = entity(&mut world);
                    world.add_component(child, Parent(parent));
                    acacia_tween::engine::clip_play(
                        &TweenClip::to(
                            TweenTarget::world_position_3d(child).unwrap(),
                            Vector3::ONE,
                            10.,
                            Default::default(),
                        )
                        .unwrap(),
                        &mut world,
                    )
                    .unwrap();
                }
                advance(&mut world, 0.);
                world
            },
            |world| {
                advance(world, 1.);
                assert_eq!(acacia_tween::engine::WorldTween::active_count(world), 0);
            },
        );
    }
    for depth in [8, 64, 256] {
        for reparent in [false, true] {
            report(
                &format!(
                    "native.hierarchy.{}.{}",
                    if reparent { "reparent" } else { "steady" },
                    depth
                ),
                || {
                    let (mut world, child) = world();
                    world.register_component::<Parent>("Parent");
                    let mut parent = entity(&mut world);
                    for _ in 1..depth {
                        let next = entity(&mut world);
                        world.add_component(next, Parent(parent));
                        parent = next;
                    }
                    if !reparent {
                        world.add_component(child, Parent(parent));
                    }
                    acacia_tween::engine::clip_play(
                        &TweenClip::to(
                            TweenTarget::world_position_3d(child).unwrap(),
                            Vector3::ONE,
                            100.,
                            Default::default(),
                        )
                        .unwrap(),
                        &mut world,
                    )
                    .unwrap();
                    advance(&mut world, 0.);
                    if reparent {
                        world.add_component(child, Parent(parent));
                    }
                    world
                },
                |world| advance(world, 0.001),
            );
        }
    }
    report(
        "native.retention.1024",
        || {
            let (world, _) = world();
            let mut sequence = TweenSequence::create();
            let child = TweenClip::delay(0.001).unwrap();
            for _ in 0..1024 {
                sequence.append(child.clone()).unwrap();
            }
            (world, sequence.to_clip().unwrap())
        },
        |(world, clip)| {
            let handle = acacia_tween::engine::clip_play(clip, world).unwrap();
            acacia_tween::engine::handle_kill(&handle, world).unwrap();
            TweenPlugin::drain_callbacks(world);
            world.swap_events();
            world.swap_events();
            assert_eq!(acacia_tween::engine::WorldTween::active_count(world), 0);
        },
    );
}
