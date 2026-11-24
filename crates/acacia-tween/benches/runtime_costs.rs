use acacia_benchmark_support::{
    BenchmarkSamples, Instructions, criterion_case, criterion_parameterized_cases,
};
use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::{
    TweenClip, TweenClock, TweenCycleMode, TweenPlugin, TweenRepeat, TweenSettings, TweenTarget,
    TweenUpdatePhase, TweenValue, runtime,
};
use criterion::{BatchSize, Criterion, criterion_main};
use glam::{Quat, Vec3};
use std::hint::black_box;

fn fixture(capacity: u32, live: u32, offset: f32) -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    TweenPlugin::initialize(
        &mut world,
        acacia_tween::TweenCapacity {
            sequences: 0,
            ..capacity.into()
        },
    )
    .unwrap();
    for _ in 0..live {
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::default());
        TweenClip::from_to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vec3::splat(offset),
            Vec3::splat(offset + 1.),
            1.,
            TweenSettings {
                repeat: TweenRepeat::forever(TweenCycleMode::Restart),
                ..Default::default()
            },
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
    }
    tick(&mut world);
    world
}

fn tick(world: &mut World) {
    runtime::advance(
        world,
        black_box(0.001),
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
}

fn suite(c: &mut Criterion<Instructions>) {
    if !std::env::args().any(|argument| argument == "--bench") {
        return;
    }
    let samples =
        BenchmarkSamples::require(&["sample-3d-minimal"]).expect("canonical sample workload");
    let offset = (samples.workload_seed("sample-3d-minimal").unwrap() % 101) as f32 / 101.;
    let mut group = c.benchmark_group("tween_runtime_costs");
    criterion_parameterized_cases!(
        group,
        [
            ("tween.tick.capacity-64.live-0", (64, 0)),
            ("tween.tick.capacity-64.live-1", (64, 1)),
            ("tween.tick.capacity-64.live-32", (64, 32)),
            ("tween.tick.capacity-64.live-33", (64, 33)),
            ("tween.tick.capacity-4096.live-32", (4096, 32)),
            ("tween.tick.capacity-65536.live-0", (65536, 0)),
            ("tween.tick.capacity-65536.live-1", (65536, 1)),
            ("tween.tick.capacity-65536.live-32", (65536, 32)),
            ("tween.tick.capacity-65536.live-33", (65536, 33)),
            ("tween.tick.capacity-65536.live-512", (65536, 512)),
        ],
        |b, &(capacity, live)| {
            let mut world = fixture(capacity, live, offset);
            b.iter(|| tick(black_box(&mut world)));
        }
    );
    criterion_case!(group, "tween.interpolate.vector3", |b| {
        b.iter(|| {
            black_box(
                TweenValue::Vec3(black_box(Vec3::splat(offset)))
                    .interpolate(black_box(TweenValue::Vec3(Vec3::ONE)), black_box(0.37)),
            )
        });
    });
    criterion_case!(group, "tween.interpolate.quaternion", |b| {
        let end = TweenValue::Quat(Quat::from_rotation_z(1. + offset));
        b.iter(|| {
            black_box(
                TweenValue::Quat(black_box(Quat::IDENTITY))
                    .interpolate(black_box(end), black_box(0.37)),
            )
        });
    });
    criterion_case!(group, "tween.component-write.position", |b| {
        let mut world = fixture(1, 0, offset);
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::default());
        b.iter(|| {
            world
                .get_component_mut::<LocalTransform3D>(black_box(entity))
                .unwrap()
                .position = black_box(Vec3::splat(offset));
        });
    });
    criterion_case!(group, "tween.deliver.native-64", |b| {
        b.iter_batched_ref(
            || {
                let mut world = fixture(64, 0, offset);
                for _ in 0..64 {
                    TweenClip::delay(0.)
                        .unwrap()
                        .play(&mut world)
                        .unwrap()
                        .on_complete(&mut world, |_| {})
                        .unwrap();
                }
                tick(&mut world);
                world
            },
            |world| {
                black_box(runtime::dispatch(world));
            },
            BatchSize::SmallInput,
        );
    });
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);
criterion_main!(benches);
