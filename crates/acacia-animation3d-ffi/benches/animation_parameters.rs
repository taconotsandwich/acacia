use acacia_animation3d_ffi::benchmarks::AnimationParameterWorkload;
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases, instruction_group};
use criterion::{BatchSize, Criterion, criterion_main};

const CHARACTERS: usize = 1024;

fn animation_parameters(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("scripting-rs.animation-parameters");
    criterion_parameterized_cases!(
        group,
        [
            ("scripting-rs.animation-parameters.set-float.immediate.1024", false),
            ("scripting-rs.animation-parameters.set-float.deferred.1024", true),
        ],
        |b, &deferred| {
            b.iter_batched_ref(
                || AnimationParameterWorkload::new(CHARACTERS, deferred),
                AnimationParameterWorkload::set,
                BatchSize::PerIteration,
            );
        }
    );
    criterion_parameterized_cases!(
        group,
        [
            ("scripting-rs.animation-parameters.get-float.immediate.1024", false),
            ("scripting-rs.animation-parameters.get-float.deferred.1024", true),
        ],
        |b, &deferred| {
            b.iter_batched_ref(
                || AnimationParameterWorkload::new(CHARACTERS, deferred),
                AnimationParameterWorkload::get,
                BatchSize::PerIteration,
            );
        }
    );
    group.finish();
}

instruction_group!(benches, animation_parameters);
criterion_main!(benches);
