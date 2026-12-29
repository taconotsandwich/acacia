//! What one whole frame of a game costs, and which part of it the time goes
//! to. Each case builds a player on the player's own plugin assembly, draws
//! its world offscreen on a clock that steps the same for every frame, and
//! reads the frames back from the profiler the player carries.
//!
//! No window is open, so nothing here is spent on acquiring or presenting a
//! swapchain image, and no frame waits for the display. The CPU time holds
//! what the profiler itself costs, which `profiler` reports.

use std::env;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use acacia_app::{App, ProfilerConfigRes, ProfilerStateRes, profiler_frame_number};
use acacia_benchmark_support::{record_context, record_measurement, set_case};
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::GpuFacts;
use acacia_profiler::{ProfilerDetailLevel, ProfilerFrame, SystemTiming};
use acacia_render::{FrameTarget, GpuProfiler};
use acacia_shader::ShaderLibrary;

#[path = "game_frame/player.rs"]
mod player;
#[path = "game_frame/worlds.rs"]
mod worlds;

use player::{PACKAGES_2D, PACKAGES_3D, PACKAGES_ANIMATED_3D};

const WARM_UP_FRAMES: usize = 120;
const MEASURED_FRAMES: usize = 240;
/// The frames after which the profiler holds everything about the one before
/// them: it stores a frame's CPU times in the next, and its GPU times, which
/// that next frame reads back, in the one after.
const SETTLING_FRAMES: usize = 2;

/// The stages that split the render system's time between them.
const RENDER_STAGES: [&str; 5] = [
    "render.prepare",
    "render.frame_passes",
    "render.before_cameras",
    "render.camera",
    "render.screen_capture",
];
/// The stages of drawing one output, inside `render.camera`. A renderer
/// prepares the camera's own draws before them.
const OUTPUT_STAGES: [&str; 6] = [
    "render.output.setup",
    "render.output.prepare",
    "render.output.build_graph",
    "render.output.warm",
    "render.output.execute",
    "render.output.finish",
];
/// The stages inside `render.output.execute`.
const GRAPH_STAGES: [&str; 5] = [
    "render.graph.compile",
    "render.graph.allocate",
    "render.graph.record",
    "render.graph.submit",
    "render.graph.release",
];

struct Case {
    id: &'static str,
    packages: &'static [&'static str],
    populate: fn(&mut App, &GpuDevice),
    /// Whether the world holds anything the camera draws.
    populated: bool,
}

const CASES: [Case; 5] = [
    Case {
        id: "game.frame.2d.empty",
        packages: PACKAGES_2D,
        populate: |app, _| worlds::empty_2d(app),
        populated: false,
    },
    Case {
        id: "game.frame.3d.empty",
        packages: PACKAGES_3D,
        populate: |app, _| worlds::empty_3d(app),
        populated: false,
    },
    Case {
        id: "game.frame.2d.sprites-1000",
        packages: PACKAGES_2D,
        populate: worlds::sprites,
        populated: true,
    },
    Case {
        id: "game.frame.3d.meshes-1000",
        packages: PACKAGES_3D,
        populate: |app, _| worlds::meshes(app),
        populated: true,
    },
    // Animation passes over every transform of a world, so a package that
    // writes the ones nothing moved shows here and in no world that turns.
    Case {
        id: "game.frame.3d.meshes-at-rest-1000",
        packages: PACKAGES_ANIMATED_3D,
        populate: |app, _| {
            worlds::meshes_at_rest(app);
        },
        populated: true,
    },
];

fn main() {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    match arguments.as_slice() {
        [command, _, destination] if command == "prepare" => {
            let packages = CASES.iter().flat_map(|case| case.packages).copied();
            player::bake_shaders(packages, Path::new(destination));
        }
        [command, directory] if command == "run" => run(Path::new(directory)),
        _ => panic!("usage: game_frame prepare ROOT DEST | run DEST"),
    }
}

fn run(directory: &Path) {
    let shaders = player::baked_shaders(directory);
    let gpu = player::open_gpu();
    record_context("gpu-adapter", &GpuFacts::from_device(&gpu).evidence_line());
    for case in &CASES {
        measure(case, &gpu, &shaders);
    }
}

fn measure(case: &Case, gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>) {
    let mut app = player::offscreen(case.id, case.packages, gpu, shaders);
    {
        let mut profiler = app.world.resource_mut::<ProfilerConfigRes>();
        profiler.0.enabled = true;
        profiler.0.detail_level = ProfilerDetailLevel::Detailed;
    }
    (case.populate)(&mut app, gpu);
    let clock = player::step_evenly(&mut app);

    let mut frame = || {
        clock.advance(&mut app);
        let started = Instant::now();
        app.update();
        let elapsed = started.elapsed();
        // The GPU ends each frame before the next begins, so a frame's times
        // never hold a wait for an earlier one.
        gpu.poll_wait().expect("the frame's GPU work completes");
        app.world
            .resource::<FrameTarget>()
            .render_result()
            .unwrap_or_else(|error| panic!("{}: the frame did not render: {error}", case.id));
        elapsed.as_secs_f64() * 1e6
    };
    for _ in 0..WARM_UP_FRAMES {
        frame();
    }
    let totals: Vec<f64> = (0..MEASURED_FRAMES).map(|_| frame()).collect();
    for _ in 0..SETTLING_FRAMES {
        frame();
    }

    player::assert_drawn(case.id, case.populated, gpu, &app);
    assert_eq!(
        app.world.resource::<GpuProfiler>().dropped_frames(),
        0,
        "{}: every frame needs its GPU times",
        case.id
    );
    let last = profiler_frame_number(&app.world).expect("the profiler numbers its frames");
    let first = last + 1 - (MEASURED_FRAMES + SETTLING_FRAMES) as u64;
    {
        let state = app.world.resource::<ProfilerStateRes>();
        let frames: Vec<&ProfilerFrame> = (first..)
            .take(MEASURED_FRAMES)
            .map(|number| state.0.get(number).expect("the profiler keeps every measured frame"))
            .collect();
        report(case, &totals, &frames);
    }
    app.shutdown().expect("the player shuts down");
}

fn report(case: &Case, totals: &[f64], frames: &[&ProfilerFrame]) {
    for frame in frames {
        assert_eq!(frame.dropped_spans, 0, "{}: every span is needed", case.id);
        assert!(!frame.gpu_passes.is_empty(), "{}: a frame has no GPU times", case.id);
        assert!(graphs(frame) > 0.0, "{}: a frame executed no graph", case.id);
        for stage in stages() {
            assert!(
                frame.spans.iter().any(|span| span.name == stage),
                "{}: a frame has no {stage}",
                case.id
            );
        }
    }
    let each = |value: &dyn Fn(&ProfilerFrame) -> f64| frames.iter().map(|frame| value(frame)).collect::<Vec<_>>();
    let time = |suffix: &str, micros: Vec<f64>| record(case, suffix, "nanoseconds", quantile(micros, 0.5) * 1e3);

    set_case(case.id);
    record_measurement("nanoseconds", quantile(totals.to_vec(), 0.5) * 1e3);
    record(case, "p90", "nanoseconds", quantile(totals.to_vec(), 0.9) * 1e3);
    time(
        "untimed",
        totals
            .iter()
            .zip(frames)
            .map(|(total, frame)| total - covered_time(&frame.systems))
            .collect(),
    );
    time("profiler", each(&|frame| system_time(frame, "::profiler_")));
    time("render", each(&render_time));
    time(
        "render.untimed",
        each(&|frame| render_time(frame) - stages_time(frame, &RENDER_STAGES)),
    );
    time(
        "render.camera.untimed",
        each(&|frame| span_time(frame, "render.camera") - stages_time(frame, &OUTPUT_STAGES)),
    );
    for stage in stages() {
        time(stage, each(&|frame| span_time(frame, stage)));
    }
    let gpu = each(&|frame| frame.gpu_passes.iter().map(|pass| pass.duration_us).sum());
    record(case, "gpu", "gpu-nanoseconds", quantile(gpu, 0.5) * 1e3);
    record(case, "render.graphs", "count", quantile(each(&graphs), 0.5));
}

fn record(case: &Case, suffix: &str, metric: &str, value: f64) {
    set_case(&format!("{}.{suffix}", case.id));
    record_measurement(metric, value);
}

fn system_time(frame: &ProfilerFrame, name: &str) -> f64 {
    let systems = frame.systems.iter().filter(|system| system.name.contains(name));
    systems.map(|system| system.duration_us).sum()
}

fn render_time(frame: &ProfilerFrame) -> f64 {
    system_time(frame, "::render_pipeline_system")
}

fn span_time(frame: &ProfilerFrame, name: &str) -> f64 {
    let spans = frame.spans.iter().filter(|span| span.name == name);
    spans.map(|span| span.duration_us).sum()
}

fn stages_time(frame: &ProfilerFrame, stages: &[&str]) -> f64 {
    stages.iter().map(|stage| span_time(frame, stage)).sum()
}

fn stages() -> impl Iterator<Item = &'static str> {
    RENDER_STAGES.into_iter().chain(OUTPUT_STAGES).chain(GRAPH_STAGES)
}

fn graphs(frame: &ProfilerFrame) -> f64 {
    let counters = frame.counters.iter().filter(|counter| counter.name == "render.graphs");
    counters.map(|counter| counter.value as f64).sum()
}

/// The time at least one system ran, counting systems that ran side by side
/// once.
fn covered_time(systems: &[SystemTiming]) -> f64 {
    let mut intervals: Vec<_> = systems
        .iter()
        .map(|system| (system.start_us, system.start_us + system.duration_us))
        .collect();
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut covered = 0.0;
    let mut reached = 0.0_f64;
    for (start, end) in intervals {
        covered += (end - start.max(reached)).max(0.0);
        reached = reached.max(end);
    }
    covered
}

/// The value at or below which `share` of `values` lie, by nearest rank.
fn quantile(mut values: Vec<f64>, share: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[(values.len() as f64 * share).ceil() as usize - 1]
}
