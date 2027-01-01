use acacia_benchmark_support::{BenchmarkSamples, Instructions, criterion_case, criterion_parameterized_cases};
use acacia_core::Vector3;
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::{TweenClip, TweenClock, TweenPlugin, TweenSettings, TweenTarget, TweenUpdatePhase};
use criterion::{BatchSize, Criterion, criterion_main};
use std::hint::black_box;

fn advance(world: &mut World, delta: f64) {
    acacia_tween::runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

fn prepared(live: u32, mode: u8, offset: f32) -> World {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    TweenPlugin::initialize(&mut world, live * 2 + 1).unwrap();
    let mut clips = Vec::with_capacity(live as usize);
    for _ in 0..live {
        let entity = world.spawn();
        world.add_component(entity, Transform3D::default());
        let clip = TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vector3::splat(offset),
            1.,
            Default::default(),
        )
        .unwrap();
        if mode == 1 {
            acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
        }
        clips.push(clip);
    }
    if mode == 1 {
        advance(&mut world, 0.);
    }
    for clip in clips {
        let clip = if mode == 2 {
            TweenClip::delay(1.).unwrap().append(clip).unwrap()
        } else {
            clip
        };
        acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    }
    if mode == 2 {
        advance(&mut world, 0.5);
    }
    world
}

fn suite(c: &mut Criterion<Instructions>) {
    if std::env::var_os("ACACIA_BENCH_RUN").is_none() {
        return;
    }
    let samples = BenchmarkSamples::require(&["sample-3d-minimal"]).unwrap();
    let offset = (samples.workload_seed("sample-3d-minimal").unwrap() % 101) as f32 / 101.;
    let mut group = c.benchmark_group("tween_admission_costs");
    criterion_case!(group, "tween.definition.construct", |b| {
        let target = TweenTarget::<Vector3>::named("position").unwrap();
        b.iter(|| {
            black_box(TweenClip::to(target.clone(), Vector3::splat(offset), 1., TweenSettings::default()).unwrap())
        });
    });
    criterion_case!(group, "tween.play.reusable-definition", |b| {
        b.iter_batched_ref(
            || {
                let mut world = World::new();
                world.register_component::<Transform3D>("Transform");
                TweenPlugin::initialize(&mut world, 1).unwrap();
                let entity = world.spawn();
                world.add_component(entity, Transform3D::default());
                let clip = TweenClip::to(
                    TweenTarget::local_position_3d(entity).unwrap(),
                    Vector3::splat(offset),
                    1.,
                    Default::default(),
                )
                .unwrap();
                acacia_tween::engine::handle_kill(
                    &acacia_tween::engine::clip_play(&clip, &mut world).unwrap(),
                    &mut world,
                )
                .unwrap();
                TweenPlugin::drain_callbacks(&mut world);
                (world, clip)
            },
            |(world, clip)| {
                black_box(acacia_tween::engine::clip_play(clip, world).unwrap());
            },
            BatchSize::PerIteration,
        );
    });
    criterion_parameterized_cases!(
        group,
        [
            ("tween.activate.unrelated-32", (32, 0)),
            ("tween.activate.unrelated-256", (256, 0)),
            ("tween.activate.unrelated-2048", (2048, 0)),
            ("tween.activate.replace-32", (32, 1)),
            ("tween.activate.replace-256", (256, 1)),
            ("tween.activate.replace-2048", (2048, 1)),
            ("tween.activate.delayed-32", (32, 2)),
            ("tween.activate.delayed-256", (256, 2)),
            ("tween.activate.delayed-2048", (2048, 2))
        ],
        |b, &(live, mode)| {
            b.iter_batched_ref(
                || prepared(live, mode, offset),
                |world| advance(world, if mode == 2 { 0.5 } else { 0. }),
                BatchSize::PerIteration,
            );
        }
    );
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);
criterion_main!(benches);
