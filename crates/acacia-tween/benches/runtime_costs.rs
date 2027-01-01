use acacia_benchmark_support::{BenchmarkSamples, Instructions, criterion_case, criterion_parameterized_cases};
use acacia_core::{Quaternion, Vector3};
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::{
    TweenClip, TweenClock, TweenCycleMode, TweenPlugin, TweenRepeat, TweenSettings, TweenTarget, TweenUpdatePhase,
    runtime,
};
use acacia_value::Value;
use criterion::{BatchSize, Criterion, criterion_main};
use std::hint::black_box;

fn fixture(capacity: u32, live: u32, offset: f32) -> World {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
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
        world.add_component(entity, Transform3D::default());
        acacia_tween::engine::clip_play(
            &TweenClip::from_to(
                TweenTarget::local_position_3d(entity).unwrap(),
                Vector3::splat(offset),
                Vector3::splat(offset + 1.),
                1.,
                TweenSettings {
                    repeat: TweenRepeat::forever(TweenCycleMode::Restart),
                    ..Default::default()
                },
            )
            .unwrap(),
            &mut world,
        )
        .unwrap();
    }
    tick(&mut world);
    world
}

fn tick(world: &mut World) {
    runtime::advance(world, black_box(0.001), TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

fn suite(c: &mut Criterion<Instructions>) {
    if std::env::var_os("ACACIA_BENCH_RUN").is_none() {
        return;
    }
    let samples = BenchmarkSamples::require(&["sample-3d-minimal"]).expect("canonical sample workload");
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
                Value::Vec3(black_box(Vector3::splat(offset)))
                    .interpolate(&black_box(Value::Vec3(Vector3::ONE)), black_box(0.37)),
            )
        });
    });
    criterion_case!(group, "tween.interpolate.quaternion", |b| {
        let end = Value::Quat(Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 1. + offset));
        b.iter(|| {
            black_box(Value::Quat(black_box(Quaternion::IDENTITY)).interpolate(black_box(&end), black_box(0.37)))
        });
    });
    criterion_case!(group, "tween.component-write.position", |b| {
        let mut world = fixture(1, 0, offset);
        let entity = world.spawn();
        world.add_component(entity, Transform3D::default());
        b.iter(|| {
            world
                .get_component_mut::<Transform3D>(black_box(entity))
                .unwrap()
                .set_local_position(black_box(Vector3::splat(offset)));
        });
    });
    criterion_case!(group, "tween.deliver.native-64", |b| {
        b.iter_batched_ref(
            || {
                let mut world = fixture(64, 0, offset);
                for _ in 0..64 {
                    acacia_tween::engine::handle_on_complete(
                        &acacia_tween::engine::clip_play(&TweenClip::delay(0.).unwrap(), &mut world).unwrap(),
                        &mut world,
                        |_| {},
                    )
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
