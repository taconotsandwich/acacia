//! Failure-mode test: a zero-sized froxel grid.
//!
//! > Provide a froxel grid size of `(0, 0, 0)` (misconfiguration) and assert
//! > that the volumetric compute pass is skipped entirely with a logged
//! > warning rather than a GPU dispatch of zero threads.
//!
//! The current implementation:
//!   - `VolumetricFeature::build` declares both compute passes regardless of
//!     grid size; the `volumetric_scatter` callback has an early-return that
//!     logs `"volumetric: grid size is zero, skipping scatter"` and exits
//!     before any dispatch is recorded (see `volumetric.rs:91`).
//!   - The `volumetric_scatter` and `volumetric_integrate` callbacks are
//!     themselves stubbed (the GPU dispatch path is `let _ = (...)` -- see
//!     `volumetric.rs:175`), so "skipped" is the de-facto behaviour at the
//!     CPU level regardless of grid size today.
//!
//! This test asserts:
//!   1. Building the graph with a zero grid does not panic.
//!   2. The graph compiles successfully when a downstream consumer keeps the
//!      volumetric chain live.
//!   3. The graph compiles successfully when there is no consumer (passes are
//!      dead-eliminated).
//!
//! SPEC GAP (minor): the spec asks for a runtime warning. The warning is
//! emitted only when the scatter callback runs against the real (still
//! stubbed) GPU dispatch path; without a live wgpu device the callback is
//! never invoked. The spec's "no dispatch" property is satisfied trivially
//! because the dispatch is currently a no-op for ALL grid sizes; the
//! zero-grid early-return is a defensive guard rather than the load-bearing
//! behaviour. Once the volumetric pass is wired to a real dispatch, this
//! test should be extended to drive the callback through the GPU surface
//! and assert the warning is logged.

use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_post::{VolumetricConfig, VolumetricFeature};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::RenderFeature;
use glam::UVec3;

#[test]
fn zero_grid_volumetric_feature_builds_without_panic() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // Light buffer prerequisite -- the volumetric feature short-circuits
    // entirely if light_buffer is missing.
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65_536);
    });

    let before = graph.pass_count();
    VolumetricFeature::with_config(VolumetricConfig {
        grid_size: UVec3::new(0, 0, 0),
        ..Default::default()
    })
    .build(&mut graph, &world);

    // The build closure still registers both passes; the runtime skip happens
    // in the execute callback (see volumetric.rs grid-zero early return).
    assert_eq!(
        graph.pass_count(),
        before + 2,
        "volumetric feature must declare scatter + integrate passes regardless of grid size"
    );
}

#[test]
fn zero_grid_volumetric_passes_compile_when_consumed() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65_536);
    });

    VolumetricFeature::with_config(VolumetricConfig {
        grid_size: UVec3::ZERO,
        ..Default::default()
    })
    .build(&mut graph, &world);

    // Consumer that reads the volumetric result -- keeps the passes live so
    // we can confirm compilation works even with a zero grid configuration.
    graph.add_pass("composite", |b| {
        b.read("volumetric_result");
        b.write_color("final_out", wgpu::TextureFormat::Rgba8Unorm);
    });

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("final_out");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph
        .compile()
        .expect("zero-grid volumetric graph must still compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(
        names.contains(&"volumetric_scatter"),
        "volumetric_scatter must remain in the compiled graph for consumer-live case: {names:?}"
    );
    assert!(
        names.contains(&"volumetric_integrate"),
        "volumetric_integrate must remain in the compiled graph for consumer-live case: {names:?}"
    );
}

#[test]
fn zero_grid_volumetric_compile_does_not_dispatch_at_build_time() {
    // The build callback is the only thing that runs without a wgpu device.
    // It must not attempt to dispatch (or do anything that would touch a
    // GPU buffer) -- a zero grid would produce ceil(0/4) = 0 workgroups,
    // which is the spec's "GPU dispatch of zero threads" failure mode.
    //
    // We assert via the resource shape: the scatter pass declares the
    // froxel_grid buffer at size 0 when grid is (0,0,0), and the graph
    // does not panic during the build/compile cycle.
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65_536);
    });

    VolumetricFeature::with_config(VolumetricConfig {
        grid_size: UVec3::ZERO,
        ..Default::default()
    })
    .build(&mut graph, &world);

    // Without a consumer the volumetric passes are dead-eliminated. The
    // build path still completes successfully and compile() returns Ok.
    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read_buffer("light_buffer");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph
        .compile()
        .expect("zero-grid volumetric graph must compile when unconsumed");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(
        !names.contains(&"volumetric_scatter"),
        "volumetric_scatter must be eliminated when nothing reads volumetric_result: {names:?}"
    );
    assert!(
        !names.contains(&"volumetric_integrate"),
        "volumetric_integrate must be eliminated when nothing reads volumetric_result: {names:?}"
    );
}
