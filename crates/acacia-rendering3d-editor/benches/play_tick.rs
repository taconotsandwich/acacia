use std::time::Duration;

use acacia_benchmark_support::Instructions;
use acacia_editor::play::frame_ring::FrameStorage;
use acacia_rendering_editor::play_tick_workload::PlayTickWorkload;
use criterion::{Criterion, measurement::Measurement};

fn idle(b: &mut criterion::Bencher<'_, Instructions>, size: (u32, u32), storage: FrameStorage) {
    let mut workload = PlayTickWorkload::new(size, storage).expect("prepare Play tick workload");
    acacia_benchmark_support::record_context("gpu-adapter", &workload.adapter_identity());
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            Instructions.start();
            workload.idle_ticks(15_000);
            Instructions.end(());
        }
        Duration::ZERO
    });
}

fn presented(b: &mut criterion::Bencher<'_, Instructions>, size: (u32, u32), storage: FrameStorage) {
    let mut workload = PlayTickWorkload::new(size, storage).expect("prepare Play tick workload");
    acacia_benchmark_support::record_context("gpu-adapter", &workload.adapter_identity());
    for _ in 0..10 {
        workload.prepare_frame();
        workload.presented_tick();
        workload.sample_presented_frame();
    }
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            for _ in 0..120 {
                workload.prepare_frame();
                Instructions.start();
                workload.presented_tick();
                Instructions.end(());
                workload.sample_presented_frame();
            }
        }
        Duration::ZERO
    });
}

fn run(c: &mut Criterion<Instructions>) {
    // The Game View draws through the rendering package's World View stages
    // and the 3D package's World View.
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_rendering_editor::register(registry);
        acacia_rendering3d_editor::register(registry);
    });
    let mut group = c.benchmark_group("editor-play-tick");
    acacia_benchmark_support::criterion_case!(group, "editor.play-tick.1280x720.memory.idle", |b| idle(
        b,
        (1280, 720),
        FrameStorage::Memory
    ),);
    acacia_benchmark_support::criterion_case!(group, "editor.play-tick.1280x720.memory.new-frame", |b| presented(
        b,
        (1280, 720),
        FrameStorage::Memory
    ),);
    acacia_benchmark_support::criterion_case!(group, "editor.play-tick.1280x720.gpu.idle", |b| {
        idle(b, (1280, 720), FrameStorage::Gpu)
    },);
    acacia_benchmark_support::criterion_case!(group, "editor.play-tick.1280x720.gpu.new-frame", |b| presented(
        b,
        (1280, 720),
        FrameStorage::Gpu
    ),);
    acacia_benchmark_support::criterion_case!(group, "editor.play-tick.1920x1080.memory.idle", |b| idle(
        b,
        (1920, 1080),
        FrameStorage::Memory
    ),);
    acacia_benchmark_support::criterion_case!(group, "editor.play-tick.1920x1080.memory.new-frame", |b| presented(
        b,
        (1920, 1080),
        FrameStorage::Memory
    ),);
    acacia_benchmark_support::criterion_case!(group, "editor.play-tick.1920x1080.gpu.idle", |b| {
        idle(b, (1920, 1080), FrameStorage::Gpu)
    },);
    acacia_benchmark_support::criterion_case!(group, "editor.play-tick.1920x1080.gpu.new-frame", |b| presented(
        b,
        (1920, 1080),
        FrameStorage::Gpu
    ),);
}

acacia_benchmark_support::instruction_group!(benches, run);
criterion::criterion_main!(benches);
