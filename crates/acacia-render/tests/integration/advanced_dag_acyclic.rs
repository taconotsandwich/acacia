//! Property: render-graph pass dependency resolution is acyclic.
//!
//! The dependency DAG formed by the advanced rendering passes
//!
//! - `ssao -> ssao_blur -> lighting`
//! - `gpu_cull -> gbuffer`
//! - `volumetric_scatter -> volumetric_integrate -> volumetric_apply`, with
//!   `volumetric_apply` fogging `hdr` after `lighting`
//! - `decals` after `gbuffer`
//!
//! compiles without cycle errors. Verified by building the full pass set
//! against the public `RenderGraph` API and asserting that
//! `RenderGraph::compile()` returns `Ok`.
//!
//! This test is intentionally placed in `acacia-render` so it does not pull
//! in `acacia-post` or `acacia-material`. It models the dependency edges
//! directly via the public render-graph builder, which is how the real
//! features connect to the graph. A companion test using the actual
//! `RenderFeature` implementations lives in
//! `crates/acacia-material/tests/integration/advanced_graph.rs`.

use acacia_gpu::TextureHandle;
use acacia_render::{RenderGraph, RenderGraphError, ResourceSizing};

/// `volumetric_integrate`: froxel_grid -> the grid-sized volumetric_volume.
fn volumetric_integrate(graph: &mut RenderGraph) {
    graph.add_compute_pass("volumetric_integrate", |b| {
        b.read_buffer("froxel_grid");
        b.write_volume(
            "volumetric_volume",
            acacia_gpu::TextureFormat::Rgba16Float,
            ResourceSizing::Fixed {
                width: 160,
                height: 90,
            },
            64,
        );
    });
}

/// `volumetric_apply`: fogs `hdr` by `depth` through volumetric_volume.
fn volumetric_apply(graph: &mut RenderGraph) {
    graph.add_pass("volumetric_apply", |b| {
        b.read("depth");
        b.read("volumetric_volume");
        b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
    });
}

#[test]
fn full_advanced_pass_set_compiles_without_cycle() {
    let mut graph = RenderGraph::new(1920, 1080);

    // upload_instances -- declares the instance_data buffer the cull pass
    // reads. Modelled after `gpu_cull::build`.
    graph.add_compute_pass("upload_instances", |b| {
        b.write_buffer(
            "instance_data",
            acacia_gpu::BufferUsages::STORAGE | acacia_gpu::BufferUsages::COPY_DST,
            65_536,
        );
    });

    // gpu_cull -- reads instance_data, writes indirect_args and visible_instances.
    graph.add_compute_pass("gpu_cull", |b| {
        b.read_buffer("instance_data");
        b.write_buffer(
            "indirect_args",
            acacia_gpu::BufferUsages::INDIRECT | acacia_gpu::BufferUsages::STORAGE,
            20,
        );
        b.write_buffer(
            "visible_instances",
            acacia_gpu::BufferUsages::STORAGE,
            65_536,
        );
    });

    // light_cull -- produces the light_buffer the volumetric scatter reads.
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", acacia_gpu::BufferUsages::STORAGE, 65_536);
    });

    // gbuffer -- consumes indirect_args (gpu_cull -> gbuffer edge) and writes
    // the deferred attachments.
    graph.add_pass("gbuffer", |b| {
        b.read_buffer("indirect_args");
        b.read_buffer("visible_instances");
        b.write_color("albedo", acacia_gpu::TextureFormat::Rgba8Unorm);
        b.write_color("normal", acacia_gpu::TextureFormat::Rgba16Float);
        b.write_color("metallic_roughness", acacia_gpu::TextureFormat::Rg8Unorm);
        b.write_color("emissive", acacia_gpu::TextureFormat::Rgba16Float);
        b.write_depth("depth", acacia_gpu::TextureFormat::Depth32Float);
    });

    // depth_copy -- emits a linearised depth resource consumed by ssao and decals.
    graph.add_compute_pass("depth_copy", |b| {
        b.read("emissive");
        b.write_color("depth_linear", acacia_gpu::TextureFormat::R32Float);
    });

    // decals -- runs after gbuffer + depth_copy; modifies albedo/normal/metallic_roughness.
    graph.add_pass("decals", |b| {
        b.read("depth_linear");
        b.write_color("albedo", acacia_gpu::TextureFormat::Rgba8Unorm);
        b.write_color("normal", acacia_gpu::TextureFormat::Rgba16Float);
        b.write_color("metallic_roughness", acacia_gpu::TextureFormat::Rg8Unorm);
    });

    // ssao -- depth_linear + normal -> ao (half-res storage texture).
    graph.add_compute_pass("ssao", |b| {
        b.read("depth_linear");
        b.read("normal");
        b.write_color_scaled("ao", acacia_gpu::TextureFormat::R32Float, 0.5);
    });

    // ssao_blur -- ao -> ao_blurred.
    graph.add_compute_pass("ssao_blur", |b| {
        b.read("ao");
        b.write_color_scaled("ao_blurred", acacia_gpu::TextureFormat::R32Float, 0.5);
    });

    // volumetric_scatter -- light_buffer -> froxel_grid.
    graph.add_compute_pass("volumetric_scatter", |b| {
        b.read_buffer("light_buffer");
        b.write_buffer(
            "froxel_grid",
            acacia_gpu::BufferUsages::STORAGE,
            1024 * 1024,
        );
    });

    volumetric_integrate(&mut graph);

    // lighting -- consumes the deferred attachments and ao_blurred.
    graph.add_pass("lighting", |b| {
        b.read("albedo");
        b.read("normal");
        b.read("metallic_roughness");
        b.read("emissive");
        b.read("ao_blurred");
        b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
    });

    // The join point of the lit scene and the volumetric chain.
    volumetric_apply(&mut graph);

    // tonemap + composite to wire `hdr` through to a swapchain output.
    graph.add_pass("tonemap", |b| {
        b.read("hdr");
        b.write_color("ldr", acacia_gpu::TextureFormat::Rgba8Unorm);
    });

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let result = graph.compile();
    match &result {
        Ok(_) => {}
        Err(RenderGraphError::CyclicDependency) => {
            panic!("advanced render graph contains a cycle");
        }
        Err(e) => panic!("advanced render graph failed to compile: {e}"),
    }
}

#[test]
fn full_pass_set_topological_order_respects_edges() {
    // Re-build the same graph and inspect the compiled topological order.
    let mut graph = RenderGraph::new(1920, 1080);

    graph.add_compute_pass("upload_instances", |b| {
        b.write_buffer(
            "instance_data",
            acacia_gpu::BufferUsages::STORAGE | acacia_gpu::BufferUsages::COPY_DST,
            65_536,
        );
    });
    graph.add_compute_pass("gpu_cull", |b| {
        b.read_buffer("instance_data");
        b.write_buffer(
            "indirect_args",
            acacia_gpu::BufferUsages::INDIRECT | acacia_gpu::BufferUsages::STORAGE,
            20,
        );
        b.write_buffer(
            "visible_instances",
            acacia_gpu::BufferUsages::STORAGE,
            65_536,
        );
    });
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", acacia_gpu::BufferUsages::STORAGE, 65_536);
    });
    graph.add_pass("gbuffer", |b| {
        b.read_buffer("indirect_args");
        b.read_buffer("visible_instances");
        b.write_color("albedo", acacia_gpu::TextureFormat::Rgba8Unorm);
        b.write_color("normal", acacia_gpu::TextureFormat::Rgba16Float);
        b.write_color("metallic_roughness", acacia_gpu::TextureFormat::Rg8Unorm);
        b.write_color("emissive", acacia_gpu::TextureFormat::Rgba16Float);
        b.write_depth("depth", acacia_gpu::TextureFormat::Depth32Float);
    });
    graph.add_compute_pass("depth_copy", |b| {
        b.read("emissive");
        b.write_color("depth_linear", acacia_gpu::TextureFormat::R32Float);
    });
    graph.add_pass("decals", |b| {
        b.read("depth_linear");
        b.write_color("albedo", acacia_gpu::TextureFormat::Rgba8Unorm);
        b.write_color("normal", acacia_gpu::TextureFormat::Rgba16Float);
        b.write_color("metallic_roughness", acacia_gpu::TextureFormat::Rg8Unorm);
    });
    graph.add_compute_pass("ssao", |b| {
        b.read("depth_linear");
        b.read("normal");
        b.write_color_scaled("ao", acacia_gpu::TextureFormat::R32Float, 0.5);
    });
    graph.add_compute_pass("ssao_blur", |b| {
        b.read("ao");
        b.write_color_scaled("ao_blurred", acacia_gpu::TextureFormat::R32Float, 0.5);
    });
    graph.add_compute_pass("volumetric_scatter", |b| {
        b.read_buffer("light_buffer");
        b.write_buffer(
            "froxel_grid",
            acacia_gpu::BufferUsages::STORAGE,
            1024 * 1024,
        );
    });
    volumetric_integrate(&mut graph);
    graph.add_pass("lighting", |b| {
        b.read("albedo");
        b.read("normal");
        b.read("metallic_roughness");
        b.read("emissive");
        b.read("ao_blurred");
        b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
    });
    volumetric_apply(&mut graph);
    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph
        .compile()
        .expect("advanced render graph should compile");
    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);

    let pos = |n: &str| -> usize {
        names
            .iter()
            .position(|&x| x == n)
            .unwrap_or_else(|| panic!("pass `{n}` missing from compiled order: {names:?}"))
    };

    // Spec edges:
    assert!(pos("upload_instances") < pos("gpu_cull"));
    assert!(pos("gpu_cull") < pos("gbuffer"));
    assert!(pos("gbuffer") < pos("depth_copy"));
    assert!(pos("depth_copy") < pos("ssao"));
    assert!(pos("ssao") < pos("ssao_blur"));
    assert!(pos("ssao_blur") < pos("lighting"));
    assert!(pos("depth_copy") < pos("decals"));
    assert!(pos("decals") < pos("lighting"));
    assert!(pos("light_cull") < pos("volumetric_scatter"));
    assert!(pos("volumetric_scatter") < pos("volumetric_integrate"));
    assert!(pos("volumetric_integrate") < pos("volumetric_apply"));
    assert!(pos("lighting") < pos("volumetric_apply"));
    assert!(pos("volumetric_apply") < pos("composite"));
}
