use acacia_core::Entity;
use acacia_scripting_core::script_commands::{push_command, take_commands, CoreCommand};
use acacia_scripting_core::types::{FfiQuat, FfiTransform3D, FfiVec3};
use criterion::{criterion_group, criterion_main, Criterion};
use std::hint::black_box;

fn bench_transform_command_queue(c: &mut Criterion) {
    let transform = FfiTransform3D {
        position: FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        rotation: FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    };

    c.bench_function("deferred_transform_command_queue_1024", |b| {
        b.iter(|| {
            for index in 0..1024 {
                push_command(CoreCommand::SetTransform {
                    entity: Entity::new(index, 1),
                    transform,
                });
            }
            black_box(take_commands());
        });
    });
}

criterion_group!(benches, bench_transform_command_queue);
criterion_main!(benches);
