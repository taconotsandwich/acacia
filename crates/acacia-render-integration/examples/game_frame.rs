//! What one whole frame of a game costs, and which part of it the time goes
//! to. Each case builds a player on the player's own plugin assembly, draws
//! its world offscreen on a clock that steps the same for every frame, and
//! reads the frames back from the profiler the player carries.
//!
//! No window is open, so nothing here is spent on acquiring or presenting a
//! swapchain image, and no frame waits for the display. The CPU time holds
//! what the profiler itself costs, which `profiler` reports.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use std::{env, fs};

use acacia_app::{App, ControlledClock, DefaultPlugins, ProfilerConfigRes, ProfilerStateRes, profiler_frame_number};
use acacia_benchmark_support::{record_context, record_measurement, set_case};
use acacia_core::ShaderBackend;
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::GpuFacts;
use acacia_profiler::{ProfilerDetailLevel, ProfilerFrame, SystemTiming};
use acacia_render::{FrameTarget, FrameTargetDescriptor, GpuProfiler};
use acacia_runtime::{OffscreenScreen, PlayerComposition, PlayerGraphics, PlayerOutput};
use acacia_shader::ShaderLibrary;

#[path = "../tests/integration/package_shaders.rs"]
mod package_shaders;
#[path = "game_frame/worlds.rs"]
mod worlds;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const STEP: f32 = 1.0 / 60.0;
const WARM_UP_FRAMES: usize = 120;
const MEASURED_FRAMES: usize = 240;
/// The frames after which the profiler holds everything about the one before
/// them: it stores a frame's CPU times in the next, and its GPU times, which
/// that next frame reads back, in the one after.
const SETTLING_FRAMES: usize = 2;

const PACKAGES_2D: &[&str] = &["acacia-core", "acacia-window", "acacia-rendering", "acacia-rendering2d"];
const PACKAGES_3D: &[&str] = &[
    "acacia-core",
    "acacia-window",
    "acacia-rendering",
    "acacia-post",
    "acacia-rendering3d",
];
const PACKAGES_ANIMATED_3D: &[&str] = &[
    "acacia-core",
    "acacia-window",
    "acacia-rendering",
    "acacia-post",
    "acacia-rendering3d",
    "acacia-animation3d",
];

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
        [command, _, destination] if command == "prepare" => prepare(Path::new(destination)),
        [command, directory] if command == "run" => run(&PathBuf::from(directory)),
        _ => panic!("usage: game_frame prepare ROOT DEST | run DEST"),
    }
}

/// Bake the shaders a build of these games would pack.
fn prepare(destination: &Path) {
    let packages: Vec<_> = CASES.iter().flat_map(|case| case.packages).collect();
    let registries = acacia_shader_aot::player_shader_registries(&package_shaders::registry().groups, &packages);
    let backends = ShaderBackend::tool_backends_for_target_os(env::consts::OS);
    let library = acacia_shader_aot::build_shader_library(&registries, &backends).expect("the engine shaders bake");
    fs::create_dir_all(destination).expect("create the fixture directory");
    fs::write(
        destination.join("shaders.acsl"),
        library.encode().expect("the shader library encodes"),
    )
    .expect("write the shader library");
}

fn run(directory: &Path) {
    let library = fs::read(directory.join("shaders.acsl")).expect("read the prepared shader library");
    let shaders = Arc::new(ShaderLibrary::decode(&library).expect("the prepared shader library decodes"));
    let gpu = GpuDevice::new_with_config(&acacia_gpu_test_support::gpu_test_graphics_config())
        .expect("open the benchmark's graphics device")
        .with_pipeline_waiting(true);
    record_context("gpu-adapter", &GpuFacts::from_device(&gpu).evidence_line());
    for case in &CASES {
        measure(case, &gpu, &shaders);
    }
}

fn player(case: &Case, gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>) -> App {
    let composition = PlayerComposition::new(
        case.packages.iter().map(|&package| package.to_owned()).collect(),
        acacia_loader::RendererManifest::default(),
        PlayerOutput::Offscreen(OffscreenScreen {
            width: WIDTH,
            height: HEIGHT,
            scale_factor: 1.0,
            focused: true,
        }),
    );
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    composition
        .add_plugins(
            &mut app,
            PlayerGraphics::Device {
                device: gpu.clone(),
                shaders: shaders.clone(),
            },
        )
        .expect("the player's plugins assemble");
    composition.apply_window_settings(&mut app, case.id);
    composition
        .apply_renderers(&mut app)
        .expect("the player's camera renderers assemble");

    let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT)
        .with_debug_readback()
        .create(gpu, &mut app.world.resource_mut::<acacia_gpu::TextureStore>());
    app.add_resource(target);

    let mut profiler = app.world.resource_mut::<ProfilerConfigRes>();
    profiler.0.enabled = true;
    profiler.0.detail_level = ProfilerDetailLevel::Detailed;
    app
}

fn measure(case: &Case, gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>) {
    let mut app = player(case, gpu, shaders);
    (case.populate)(&mut app, gpu);
    let clock = ControlledClock {
        frame_delta: STEP,
        fixed_delta: Some(STEP),
    };
    acacia_runtime::apply_controlled_clock(&mut app, clock).expect("the clock's step is valid");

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

    assert_drawn(case, gpu, &app);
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

/// Refuse a picture the game did not draw. The background of every world is
/// a colour of its own, so a target nothing wrote to differs from it.
fn assert_drawn(case: &Case, gpu: &GpuDevice, app: &App) {
    let target = app.world.resource::<FrameTarget>();
    let textures = app.world.resource::<acacia_gpu::TextureStore>();
    let texture = textures
        .texture(target.texture)
        .expect("the frame target has a texture");
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(gpu, texture, WIDTH, HEIGHT));
    let background = &pixels[..3];
    assert!(
        background[0] < background[1] && background[1] < background[2],
        "{}: the camera's background is missing, found {background:?}",
        case.id
    );
    let covered = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel.iter().zip(background).any(|(a, b)| a.abs_diff(*b) > 16))
        .count() as f64
        / f64::from(WIDTH * HEIGHT);
    let expected = if case.populated { 0.1..=0.9 } else { 0.0..=0.0 };
    assert!(
        expected.contains(&covered),
        "{}: the world covers {covered} of the picture, expected {expected:?}",
        case.id
    );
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
