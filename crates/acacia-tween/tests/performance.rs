#![cfg(feature = "dimension-3d")]
use acacia_benchmark_support::ThreadCountingAllocator;
use acacia_core::Vector3;
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::*;
#[path = "support/performance.rs"]
mod metrics;
use metrics::report;

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

fn world() -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    TweenPlugin::initialize(&mut world, 8192).unwrap();
    let entity = entity(&mut world);
    (world, entity)
}
fn entity(world: &mut World) -> acacia_core::Entity {
    let entity = world.spawn();
    world.add_component(entity, Transform3D::default());
    entity
}
fn movement(entity: acacia_core::Entity, settings: TweenSettings) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vector3::ONE,
        100.,
        settings,
    )
    .unwrap()
}
fn advance(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

#[test]
#[ignore = "Explicit performance run; emit measurements outside Git"]
fn playback_costs() {
    for children in [1, 16, 128] {
        for cold in [false, true] {
            report(
                &format!("native.play.{}.{}", if cold { "cold" } else { "warm" }, children),
                || {
                    let (mut world, entity) = world();
                    let mut clip = movement(entity, Default::default());
                    for _ in 1..children {
                        clip = clip.append(movement(entity, Default::default())).unwrap();
                    }
                    if !cold {
                        for _ in 0..16 {
                            acacia_tween::engine::handle_kill(
                                &acacia_tween::engine::clip_play(&clip, &mut world).unwrap(),
                                &mut world,
                            )
                            .unwrap();
                            TweenPlugin::drain_callbacks(&mut world);
                        }
                    }
                    (world, clip)
                },
                |(world, clip)| {
                    std::hint::black_box(acacia_tween::engine::clip_play(clip, world).unwrap());
                },
            );
        }
    }
    report(
        "native.play.oneshot.1",
        || {
            let (mut world, entity) = world();
            for _ in 0..16 {
                acacia_tween::engine::handle_kill(
                    &acacia_tween::engine::clip_play(&movement(entity, Default::default()), &mut world).unwrap(),
                    &mut world,
                )
                .unwrap();
                TweenPlugin::drain_callbacks(&mut world);
            }
            (world, entity)
        },
        |(world, entity)| {
            std::hint::black_box(
                acacia_tween::engine::clip_play(&movement(*entity, Default::default()), world).unwrap(),
            );
        },
    );
    for count in [32, 256, 2048] {
        for mode in [
            "active-replace",
            "active-reject",
            "active-coexist",
            "adjacent-active",
            "unrelated",
            "crowded",
            "component",
            "delayed",
            "mixed",
            "steady",
            "frame",
            "delivery",
        ] {
            report(
                &format!("native.{mode}.{count}"),
                || {
                    let (mut world, shared) = world();
                    if mode.starts_with("active-") || mode == "adjacent-active" {
                        for _ in 0..count {
                            let settings = TweenSettings {
                                conflict: TweenConflictPolicy::Coexist,
                                ..Default::default()
                            };
                            let clip = if mode == "adjacent-active" {
                                TweenClip::to(
                                    TweenTarget::axis(TweenTarget::local_position_3d(shared).unwrap(), TweenAxis::X)
                                        .unwrap(),
                                    1.,
                                    100.,
                                    settings,
                                )
                                .unwrap()
                            } else {
                                movement(shared, settings)
                            };
                            acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
                        }
                        advance(&mut world, 0.);
                    }
                    for i in 0..count {
                        let target = if matches!(mode, "crowded" | "component" | "adjacent-active")
                            || mode.starts_with("active-")
                        {
                            shared
                        } else {
                            entity(&mut world)
                        };
                        let mut settings = TweenSettings::default();
                        if mode == "active-reject" {
                            settings.conflict = TweenConflictPolicy::Reject;
                        }
                        if mode == "active-coexist" {
                            settings.conflict = TweenConflictPolicy::Coexist;
                        }
                        if mode == "delayed" {
                            settings.delay = 1.;
                        }
                        if mode == "mixed" {
                            settings.clock = if (i / 4) % 2 == 0 {
                                TweenClock::GAME
                            } else {
                                TweenClock::REAL
                            };
                            settings.update_phase = [
                                TweenUpdatePhase::Update,
                                TweenUpdatePhase::FixedUpdate,
                                TweenUpdatePhase::LateUpdate,
                                TweenUpdatePhase::EarlyUpdate,
                            ][i % 4];
                        }
                        let clip = if mode == "adjacent-active" {
                            TweenClip::to(
                                TweenTarget::axis(TweenTarget::local_position_3d(target).unwrap(), TweenAxis::Y)
                                    .unwrap(),
                                1.,
                                100.,
                                settings,
                            )
                            .unwrap()
                        } else if mode == "component" {
                            TweenClip::to(
                                TweenTarget::axis(
                                    TweenTarget::local_position_3d(target).unwrap(),
                                    [TweenAxis::X, TweenAxis::Y, TweenAxis::Z][i % 3],
                                )
                                .unwrap(),
                                1.,
                                100.,
                                settings,
                            )
                            .unwrap()
                        } else if mode == "delivery" {
                            TweenClip::delay(0.).unwrap()
                        } else {
                            movement(target, settings)
                        };
                        let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
                        if mode == "delivery" {
                            acacia_tween::engine::handle_on_complete(&handle, &mut world, |_| {}).unwrap();
                        }
                    }
                    if mode == "mixed" {
                        for phase in [
                            TweenUpdatePhase::Update,
                            TweenUpdatePhase::FixedUpdate,
                            TweenUpdatePhase::LateUpdate,
                            TweenUpdatePhase::EarlyUpdate,
                        ] {
                            for clock in [TweenClock::GAME, TweenClock::REAL] {
                                runtime::advance(&mut world, 0., clock, phase).unwrap();
                            }
                        }
                    }
                    if matches!(mode, "steady" | "frame" | "delivery") {
                        advance(&mut world, 0.);
                    }
                    world
                },
                |world| {
                    if mode == "delivery" {
                        assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
                    } else if matches!(mode, "mixed" | "frame") {
                        // A scheduled frame steps both clocks in every phase, whichever
                        // domains actually hold playbacks.
                        for phase in [
                            TweenUpdatePhase::Update,
                            TweenUpdatePhase::FixedUpdate,
                            TweenUpdatePhase::LateUpdate,
                            TweenUpdatePhase::EarlyUpdate,
                        ] {
                            for clock in [TweenClock::GAME, TweenClock::REAL] {
                                runtime::advance(world, 0.001, clock, phase).unwrap();
                            }
                        }
                    } else {
                        advance(world, if mode == "delayed" { 1.001 } else { 0.001 });
                    }
                },
            );
        }
    }
    for children in [16, 128] {
        report(
            &format!("native.boundaries.{children}"),
            || {
                let (mut world, entity) = world();
                let leaf = TweenClip::to(
                    TweenTarget::local_position_3d(entity).unwrap(),
                    Vector3::ONE,
                    0.001,
                    Default::default(),
                )
                .unwrap();
                let mut clip = leaf.clone();
                for _ in 1..children {
                    clip = clip.append(leaf.clone()).unwrap();
                }
                acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
                world
            },
            |world| advance(world, 1.),
        );
    }
}

#[path = "performance/remaining.rs"]
mod remaining;
