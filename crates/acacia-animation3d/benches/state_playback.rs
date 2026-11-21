use acacia_animation3d::systems::benchmarks::state_playback::{
    PlaybackMode, PlaybackSnapshotWorkload, StatePlaybackWorkload,
};
use acacia_benchmark_support::{
    Instructions, criterion_parameterized_cases, instruction_group, record_measurement,
};
use criterion::{BatchSize, Criterion, criterion_main};

fn state_playback(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("animation.playback");
    criterion_parameterized_cases!(
        group,
        [
            ("animation.playback.idle.64", (64, PlaybackMode::Idle)),
            ("animation.playback.idle.1024", (1024, PlaybackMode::Idle)),
            ("animation.playback.idle.4096", (4096, PlaybackMode::Idle)),
            ("animation.playback.held.64", (64, PlaybackMode::Held)),
            ("animation.playback.held.1024", (1024, PlaybackMode::Held)),
            ("animation.playback.held.4096", (4096, PlaybackMode::Held)),
            ("animation.playback.waiting.64", (64, PlaybackMode::Waiting)),
            (
                "animation.playback.waiting.1024",
                (1024, PlaybackMode::Waiting)
            ),
            (
                "animation.playback.waiting.4096",
                (4096, PlaybackMode::Waiting)
            ),
            (
                "animation.playback.decisions.64",
                (64, PlaybackMode::Decisions)
            ),
            (
                "animation.playback.decisions.1024",
                (1024, PlaybackMode::Decisions)
            ),
            (
                "animation.playback.decisions.4096",
                (4096, PlaybackMode::Decisions)
            ),
            (
                "animation.playback.every-update.64",
                (64, PlaybackMode::EveryUpdate)
            ),
            (
                "animation.playback.every-update.1024",
                (1024, PlaybackMode::EveryUpdate)
            ),
            (
                "animation.playback.every-update.4096",
                (4096, PlaybackMode::EveryUpdate)
            ),
        ],
        |b, &(characters, mode)| {
            let mut workload = StatePlaybackWorkload::new(characters, mode);
            b.iter(|| workload.run());
        }
    );
    criterion_parameterized_cases!(
        group,
        [
            ("animation.playback.requests.64", 64),
            ("animation.playback.requests.1024", 1024),
            ("animation.playback.requests.4096", 4096),
        ],
        |b, &characters| {
            b.iter_batched_ref(
                || StatePlaybackWorkload::new(characters, PlaybackMode::Requests),
                StatePlaybackWorkload::run,
                BatchSize::PerIteration,
            );
        }
    );
    criterion_parameterized_cases!(
        group,
        [
            ("animation.playback.snapshot.empty", false),
            ("animation.playback.snapshot.channel", true),
        ],
        |b, &with_channel| {
            let workload = PlaybackSnapshotWorkload::new(with_channel);
            record_measurement("bytes", workload.bytes().len() as f64);
            b.iter(|| workload.run());
        }
    );
    group.finish();
}

instruction_group!(benches, state_playback);
criterion_main!(benches);
