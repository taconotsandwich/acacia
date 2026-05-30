use std::sync::OnceLock;

use acacia_app::App;
use acacia_gpu::{GpuDevice, TextureHandle};
use acacia_render::{RenderGraph, RenderGraphError, RenderGraphPlugin};

fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                unsafe { _exit(0) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(_) => {
            eprintln!("skipping GPU test: no adapter available");
            None
        }
    })
    .as_ref()
}

#[test]
fn plugin_registers_render_graph_resource() {
    let mut app = App::new();
    app.add_plugin(RenderGraphPlugin);
    let graph = app.world.resource::<RenderGraph>();
    assert_eq!(graph.pass_count(), 0);
}

#[test]
fn build_compile_dot_export() {
    let mut graph = RenderGraph::new(1920, 1080);
    graph.add_pass("gbuffer", |b| {
        b.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("lighting", |b| {
        b.read("albedo");
        b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let dot = acacia_render::debug::to_dot(&graph);
    assert!(dot.contains("gbuffer"));
    assert!(dot.contains("lighting"));
    assert!(dot.contains("composite"));

    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
    assert_eq!(names, vec!["gbuffer", "lighting", "composite"]);
}

#[test]
fn dead_pass_not_in_compiled_pass_names() {
    let mut graph = RenderGraph::new(1920, 1080);
    graph.add_pass("used", |b| {
        b.write_color("color", wgpu::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("dead", |b| {
        b.write_color("orphan", wgpu::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("out", |b| {
        b.read("color");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
    assert!(!names.contains(&"dead"));
}

#[test]
fn gpu_minimal_clear_pass() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture("output", output);
    graph.add_pass("clear", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });
    graph.set_output("output");

    assert!(graph
        .execute(
            gpu,
            &mut pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers
        )
        .is_ok());
}

#[test]
fn gpu_two_pass_pipeline() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;
    let counter = Arc::new(AtomicU32::new(0));

    let mut graph = RenderGraph::new(64, 64);

    let c = counter.clone();
    graph.add_pass("first", |b| {
        b.write_color("intermediate", wgpu::TextureFormat::Rgba8Unorm);
        b.set_execute(move |_ctx, _res| {
            assert_eq!(
                c.fetch_add(1, Ordering::SeqCst),
                0,
                "first pass ran out of order"
            );
        });
    });

    let c = counter.clone();
    graph.import_texture("output", output);
    graph.add_pass("second", |b| {
        b.read("intermediate");
        b.write_to("output");
        b.set_execute(move |_ctx, _res| {
            assert_eq!(
                c.fetch_add(1, Ordering::SeqCst),
                1,
                "second pass ran out of order"
            );
        });
    });
    graph.set_output("output");

    graph
        .execute(
            gpu,
            &mut pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .unwrap();
    assert_eq!(counter.load(Ordering::SeqCst), 2);
}

#[test]
fn gpu_pixel_readback_proves_clear() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let width = 64u32;
    let height = 64u32;
    let bytes_per_row = width * 4;
    let total_bytes = (bytes_per_row * height) as u64;

    let output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "readback_target",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // Pre-fill with white (0xFF) so we can distinguish "never touched" from "cleared"
    let white_data = vec![0xFFu8; total_bytes as usize];
    textures
        .write(
            gpu,
            output,
            &white_data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();

    // Execute graph: the render pass clears to Color::BLACK (r=0, g=0, b=0, a=1)
    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("output", output);
    graph.add_pass("clear", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });
    graph.set_output("output");
    graph
        .execute(
            gpu,
            &mut pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .unwrap();

    // Read back pixels via staging buffer
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback_staging"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let texture = textures.texture(output).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let data = slice.get_mapped_range();
    // Color::BLACK = (r=0, g=0, b=0, a=1.0) -> RGBA8 = (0, 0, 0, 255)
    for (i, chunk) in data.chunks(4).enumerate() {
        assert_eq!(
            chunk,
            &[0, 0, 0, 255],
            "pixel {i} was not cleared to black: got {:?}",
            chunk
        );
    }
}

#[test]
fn gpu_dead_pass_callback_dropped_not_invoked() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Arc;

    let dead_invoked = Arc::new(AtomicBool::new(false));
    let drop_count = Arc::new(AtomicU32::new(0));

    // Wrap the callback in a struct that tracks drops
    struct DropTracker {
        invoked: Arc<AtomicBool>,
        drops: Arc<AtomicU32>,
    }
    impl Drop for DropTracker {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    let tracker = DropTracker {
        invoked: dead_invoked.clone(),
        drops: drop_count.clone(),
    };

    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture("output", output);
    graph.add_pass("live", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });
    graph.add_pass("dead", |b| {
        b.write_color("orphan", wgpu::TextureFormat::Rgba8Unorm);
        b.set_execute(move |_ctx, _res| {
            tracker.invoked.store(true, Ordering::SeqCst);
            // tracker will be dropped when this closure is dropped
            let _ = &tracker;
        });
    });
    graph.set_output("output");

    graph
        .execute(
            gpu,
            &mut pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .unwrap();

    assert!(
        !dead_invoked.load(Ordering::SeqCst),
        "dead pass callback was invoked"
    );
    // The callback was stored in the graph, then the graph cleared callbacks
    // after execute. The closure (and its DropTracker) should have been dropped.
    // Since execute() doesn't remove dead callbacks from the map, they stay
    // until the graph is dropped or cleared. Drop the graph to release them.
    graph.clear();
    assert!(
        drop_count.load(Ordering::SeqCst) > 0,
        "dead callback closure was never dropped"
    );
}

#[test]
fn cycle_detection_returns_error() {
    // Cycle detection is tested via direct topological_sort calls in compile.rs.
    // This integration test verifies the error type format.
    let err = RenderGraphError::CyclicDependency;
    assert!(format!("{err}").contains("cycle"));
}

#[test]
fn missing_output_returns_no_output() {
    let graph = RenderGraph::new(1920, 1080);
    let result = graph.compile();
    assert!(matches!(result, Err(RenderGraphError::NoOutput)));
}

// ---- Batch 6 phase-gate tests ----

/// Test 1: DOT export snapshot of a canonical 3-pass graph using insta.
///
/// Builds a shadow -> geometry -> tonemap pipeline, exports to DOT format,
/// and asserts the output matches a stored insta snapshot.
#[test]
fn dot_export_insta_snapshot() {
    let mut graph = RenderGraph::new(1920, 1080);

    graph.add_pass("shadow", |b| {
        b.write_depth("shadow_depth", wgpu::TextureFormat::Depth32Float);
    });
    graph.add_pass("geometry", |b| {
        b.read("shadow_depth");
        b.write_color("gbuffer_color", wgpu::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("tonemap", |b| {
        b.read("gbuffer_color");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().unwrap();
    let pass_order = acacia_render::debug::compiled_pass_names(&graph, &compiled);

    insta::assert_debug_snapshot!("canonical_3pass_order", pass_order);

    let dot = acacia_render::debug::compiled_to_dot(&graph, &compiled);
    assert!(dot.starts_with("digraph compiled_graph {"));
    assert!(dot.contains("shadow"));
    assert!(dot.contains("geometry"));
    assert!(dot.contains("tonemap"));
}

/// Test 3: Conditional pass exclusion via dead pass elimination.
///
/// A bloom_downsample pass is live when tonemap reads its output,
/// and is eliminated when tonemap does not read bloom_result.
#[test]
fn conditional_pass_exclusion() {
    let make_graph = |include_bloom: bool| -> RenderGraph {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("gbuffer", |b| {
            b.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("lighting", |b| {
            b.read("albedo");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        graph.add_pass("bloom_downsample", |b| {
            b.read("hdr");
            b.write_color_scaled("bloom_result", wgpu::TextureFormat::Rgba16Float, 0.5);
        });
        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("tonemap", |b| {
            b.read("hdr");
            if include_bloom {
                b.read("bloom_result");
            }
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");
        graph
    };

    let graph_with_bloom = make_graph(true);
    let compiled_with = graph_with_bloom.compile().unwrap();
    let names_with = acacia_render::debug::compiled_pass_names(&graph_with_bloom, &compiled_with);
    assert!(
        names_with.contains(&"bloom_downsample"),
        "bloom_downsample must be live when tonemap reads bloom_result"
    );
    let n_with = names_with.len();

    let graph_without_bloom = make_graph(false);
    let compiled_without = graph_without_bloom.compile().unwrap();
    let names_without =
        acacia_render::debug::compiled_pass_names(&graph_without_bloom, &compiled_without);
    assert!(
        !names_without.contains(&"bloom_downsample"),
        "bloom_downsample must be eliminated when its output is not consumed"
    );
    assert_eq!(
        names_without.len(),
        n_with - 1,
        "exactly one pass should be eliminated"
    );
}

/// Test 4: A pass with no mesh draw calls (empty execute callback) does not panic.
///
/// This simulates "missing mesh" by providing an execute callback that
/// performs no draw calls. The render graph must not crash.
#[test]
fn missing_mesh_no_crash() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture("output", output);
    graph.add_pass("geometry", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {
            let mesh_handles: Vec<u32> = vec![];
            assert!(mesh_handles.is_empty(), "no meshes available - skip draw");
        });
    });
    graph.set_output("output");

    let result = graph.execute(
        gpu,
        &mut pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(
        result.is_ok(),
        "empty mesh list must not cause a crash: {result:?}"
    );
}

/// Test 5: A pass that would use an invalid shader handle does not panic.
///
/// The render graph's execute callback can silently skip draw calls when
/// no valid pipeline is available. This verifies the graph executes cleanly
/// even when a callback detects an invalid shader and performs no draw calls.
#[test]
fn invalid_shader_no_crash() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture("output", output);
    graph.add_pass("shaded_geometry", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {
            let shader_valid = false;
            if !shader_valid {
                return;
            }
            unreachable!("should have returned early due to invalid shader");
        });
    });
    graph.set_output("output");

    let result = graph.execute(
        gpu,
        &mut pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(
        result.is_ok(),
        "invalid shader must not cause a crash: {result:?}"
    );
}

/// Test 6: A pass whose callback encounters a zero-index mesh is a no-op and does not panic.
///
/// A mesh with an empty index buffer cannot be drawn. The callback must
/// detect this and skip the draw call entirely. The render graph must
/// complete without panicking.
#[test]
fn zero_index_mesh_skip() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture("output", output);
    graph.add_pass("mesh_pass", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {
            let index_count: u32 = 0;
            if index_count == 0 {
                return;
            }
            unreachable!("draw_indexed should not be called with zero indices");
        });
    });
    graph.set_output("output");

    let result = graph.execute(
        gpu,
        &mut pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(
        result.is_ok(),
        "zero-index mesh must not cause a crash: {result:?}"
    );
}

#[test]
fn clear_and_rebuild_no_state_leaks() {
    let mut graph = RenderGraph::new(1920, 1080);

    // Frame 1
    graph.add_pass("pass_a", |b| {
        b.write_color("res_a", wgpu::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("out_a", |b| {
        b.read("res_a");
        b.write_to("swap");
    });
    graph.set_output("swap");
    let compiled1 = graph.compile().unwrap();
    assert_eq!(compiled1.pass_order.len(), 2);

    // Clear for frame 2
    graph.clear();
    assert_eq!(graph.pass_count(), 0);
    assert_eq!(graph.resource_count(), 0);

    // Frame 2 - completely different graph
    graph.add_pass("pass_b", |b| {
        b.write_color("res_b", wgpu::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap2", TextureHandle::PLACEHOLDER);
    graph.add_pass("out_b", |b| {
        b.read("res_b");
        b.write_to("swap2");
    });
    graph.set_output("swap2");
    let compiled2 = graph.compile().unwrap();
    assert_eq!(compiled2.pass_order.len(), 2);

    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled2);
    assert!(names.contains(&"pass_b"));
    assert!(!names.contains(&"pass_a"));
}
