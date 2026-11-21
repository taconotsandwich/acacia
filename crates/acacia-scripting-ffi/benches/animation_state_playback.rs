use acacia_benchmark_support::{Instructions, criterion_parameterized_cases, instruction_group};
use acacia_scripting_ffi::ffi::animation::benchmarks::AnimationDispatchWorkload;
use criterion::{BatchSize, Criterion, criterion_main};

fn animation_state_playback(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("scripting-rs.animation-playback");
    criterion_parameterized_cases!(
        group,
        [
            ("scripting-rs.animation-playback.immediate.64", (64, false)),
            (
                "scripting-rs.animation-playback.immediate.1024",
                (1024, false)
            ),
            (
                "scripting-rs.animation-playback.immediate.4096",
                (4096, false)
            ),
            ("scripting-rs.animation-playback.deferred.64", (64, true)),
            (
                "scripting-rs.animation-playback.deferred.1024",
                (1024, true)
            ),
            (
                "scripting-rs.animation-playback.deferred.4096",
                (4096, true)
            ),
        ],
        |b, &(characters, deferred)| {
            b.iter_batched_ref(
                || AnimationDispatchWorkload::new(characters, deferred),
                AnimationDispatchWorkload::run,
                BatchSize::PerIteration,
            );
        }
    );
    group.finish();
}

instruction_group!(benches, animation_state_playback);
criterion_main!(benches);
