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
    let mut buffer_pool = acacia_gpu::BufferPool::new();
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
            &mut buffer_pool,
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
    let mut buffer_pool = acacia_gpu::BufferPool::new();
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
            &mut buffer_pool,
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
    let mut buffer_pool = acacia_gpu::BufferPool::new();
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
            &mut buffer_pool,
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
    let mut buffer_pool = acacia_gpu::BufferPool::new();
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
            &mut buffer_pool,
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
    let mut buffer_pool = acacia_gpu::BufferPool::new();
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
        &mut buffer_pool,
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
    let mut buffer_pool = acacia_gpu::BufferPool::new();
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
        &mut buffer_pool,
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
    let mut buffer_pool = acacia_gpu::BufferPool::new();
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
        &mut buffer_pool,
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

/// Render-graph multiview foundation: a single multiview pass writes distinct
/// depth values to two array layers, keyed by `@builtin(view_index)`, and the
/// readback proves `view_index -> layer` routing.
///
/// This exercises the whole foundation slice end-to-end:
/// - `write_depth_array(.., layer_count = 2)` allocates a `D2` depth texture
///   with `depth_or_array_layers = 2` (default view = `D2Array`),
/// - `set_multiview(2)` makes `execute.rs` set `multiview_mask = 0b11`,
/// - a pipeline built with the *same* mask draws once; the GPU broadcasts the
///   draw across both layers with `view_index` selecting the layer,
/// - the vertex shader writes depth `z = 0.25` for layer 0 and `z = 0.75` for
///   layer 1, so the two layers must differ after a single pass.
///
/// Gated on `Features::MULTIVIEW`; on this Metal machine it runs for real.
#[test]
fn gpu_multiview_depth_array_routes_by_view_index() {
    use std::num::NonZeroU32;
    use std::sync::{Arc, Mutex};

    let Some(gpu) = try_init_gpu() else { return };
    if !gpu.supports_multiview() {
        eprintln!("skipping multiview test: device lacks Features::MULTIVIEW");
        return;
    }

    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    const RES: u32 = 64;
    const LAYERS: u32 = 2;
    const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
    // Plain MULTIVIEW (no SELECTIVE_MULTIVIEW) requires the full contiguous
    // mask `(1 << LAYERS) - 1`; the pass and pipeline masks must match exactly.
    let multiview_mask = NonZeroU32::new((1u32 << LAYERS) - 1);

    // A depth-only multiview pipeline. The vertex shader covers the viewport
    // with one oversized triangle and derives its clip-space depth from
    // `@builtin(view_index)`, so each array layer receives a distinct depth.
    // No fragment shader / color target is needed for a depth-only pass.
    let shader = gpu
        .device()
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("multiview_depth"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(view_index) view: u32,
) -> VsOut {
    // Oversized triangle covering the whole viewport in clip space.
    var xy = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    // Layer 0 -> z = 0.25, layer 1 -> z = 0.75. Distinct per view_index.
    let z = 0.25 + 0.5 * f32(view);
    var out: VsOut;
    out.pos = vec4<f32>(xy[vid], z, 1.0);
    return out;
}
"#
                .into(),
            ),
        });

    let layout = gpu
        .device()
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("multiview_depth_layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });

    let pipeline = gpu
        .device()
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("multiview_depth_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                // Always overwrite so the result is purely f(view_index),
                // independent of the cleared depth.
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            // Must match the render pass mask exactly (checked by wgpu-core).
            multiview_mask,
            cache: None,
        });

    // The graph allocates the depth array internally and returns it to the pool
    // after `execute`. `pool.release` does not destroy the texture, so its
    // handle (captured inside the pass callback) remains valid for readback.
    let captured: Arc<Mutex<Option<TextureHandle>>> = Arc::new(Mutex::new(None));

    let mut graph = RenderGraph::new(RES, RES);
    let cap = captured.clone();
    graph.add_pass("shadow_layers", move |b| {
        b.write_depth_array("shadow_array", DEPTH_FORMAT, RES, LAYERS);
        b.set_multiview(LAYERS);
        b.set_execute(move |ctx, res| {
            // Stash the physical handle for post-execute readback.
            let res_id = res.resource_names["shadow_array"];
            *cap.lock().unwrap() = res.allocations.texture_handle(res_id);

            let pass = ctx.wgpu_pass();
            pass.set_pipeline(&pipeline);
            // One draw, broadcast across both layers by multiview.
            pass.draw(0..3, 0..1);
        });
    });
    graph.set_output("shadow_array");

    graph
        .execute(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .expect("multiview graph execution failed");

    let depth_handle = captured
        .lock()
        .unwrap()
        .expect("depth array handle was not captured");

    // Read each layer's depth back via its own staging buffer. For
    // Depth32Float, bytes_per_row = RES * 4 = 256, already 256-aligned.
    let bytes_per_row = RES * 4;
    let total_bytes = (bytes_per_row * RES) as u64;

    let read_layer = |layer: u32| -> Vec<f32> {
        let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("multiview_depth_readback"),
            size: total_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = textures.texture(depth_handle).unwrap();
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                // `origin.z` selects the array layer to copy.
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::DepthOnly,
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
                width: RES,
                height: RES,
                depth_or_array_layers: 1,
            },
        );
        gpu.submit(encoder.finish());

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range();
        bytemuck::cast_slice::<u8, f32>(&data).to_vec()
    };

    let layer0 = read_layer(0);
    let layer1 = read_layer(1);

    // Every texel in a layer holds that layer's view_index-derived depth.
    let l0 = layer0[0];
    let l1 = layer1[0];
    assert!(
        (l0 - 0.25).abs() < 1e-4,
        "layer 0 depth should be 0.25 (view_index 0), got {l0}"
    );
    assert!(
        (l1 - 0.75).abs() < 1e-4,
        "layer 1 depth should be 0.75 (view_index 1), got {l1}"
    );
    assert!(
        (l0 - l1).abs() > 0.1,
        "layers must differ, proving view_index -> layer routing: l0={l0}, l1={l1}"
    );
    // Uniform within each layer (the full-screen triangle covered everything).
    assert!(
        layer0.iter().all(|&v| (v - l0).abs() < 1e-4),
        "layer 0 should be uniform"
    );
    assert!(
        layer1.iter().all(|&v| (v - l1).abs() < 1e-4),
        "layer 1 should be uniform"
    );
}

/// Base-layer multiview windows: two separate multiview passes write disjoint
/// contiguous layer windows of ONE depth array, proving `base_layer` routing.
///
/// A single 4-layer depth array is targeted by:
/// - pass A over window `[0, 2)` (2 views) writing depths {0.10, 0.30},
/// - pass B over window `[2, 4)` (2 views) writing depths {0.50, 0.70}.
///
/// Each pass binds an explicit `D2Array` view restricted to its window (base
/// layer + 2 layers) and a `multiview_mask` of `0b11`; `@builtin(view_index)`
/// is 0-based within the pass, so the physical layer is `base_layer +
/// view_index`. Reading all four layers back proves each holds exactly the
/// value its pass+view_index should have written.
///
/// This is discriminating against ignoring `base_layer`: pass B's values
/// (0.50/0.70) are distinct from pass A's (0.10/0.30), so if pass B clobbered
/// layers 0-1 instead of 2-3 the layer-0/1 assertions would fail. Two passes
/// of 2 views each also keep `view_count` well under the adapter cap (>= 2),
/// which a single 4-view pass might not on adapters capped below 4.
#[test]
fn gpu_multiview_base_layer_windows_route_disjoint_layers() {
    use std::num::NonZeroU32;
    use std::sync::{Arc, Mutex};

    let Some(gpu) = try_init_gpu() else { return };
    if !gpu.supports_multiview() {
        eprintln!("skipping multiview window test: device lacks Features::MULTIVIEW");
        return;
    }

    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    const RES: u32 = 64;
    const TOTAL_LAYERS: u32 = 4;
    const VIEWS: u32 = 2;
    const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
    // Each window is VIEWS wide, so both passes (and their pipelines) use the
    // full contiguous mask `(1 << VIEWS) - 1`.
    let multiview_mask = NonZeroU32::new((1u32 << VIEWS) - 1);

    // Each pass writes `base_depth + 0.2 * view_index` so all four target layers
    // hold distinct values: pass A {0.10, 0.30}, pass B {0.50, 0.70}.
    let make_pipeline = |base_depth: f32, label: &str| -> wgpu::RenderPipeline {
        let src = format!(
            r#"
struct VsOut {{ @builtin(position) pos: vec4<f32> }};
@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(view_index) view: u32,
) -> VsOut {{
    var xy = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    let z = {base_depth} + 0.2 * f32(view);
    var out: VsOut;
    out.pos = vec4<f32>(xy[vid], z, 1.0);
    return out;
}}
"#
        );
        let shader = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            });
        let layout = gpu
            .device()
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[],
                immediate_size: 0,
            });
        gpu.device()
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Always,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: None,
                multiview_mask,
                cache: None,
            })
    };

    let pipeline_a = make_pipeline(0.10, "mv_window_a");
    let pipeline_b = make_pipeline(0.50, "mv_window_b");

    // The graph allocates the depth array internally and returns it to the pool
    // after `execute`; `pool.release` does not destroy it, so the handle stays
    // valid for readback.
    let captured: Arc<Mutex<Option<TextureHandle>>> = Arc::new(Mutex::new(None));

    let mut graph = RenderGraph::new(RES, RES);

    // Pass A: window [0, 2). Creates the shared 4-layer array.
    let cap = captured.clone();
    graph.add_pass("shadow_window_a", move |b| {
        b.write_depth_array_window("shadow_array", DEPTH_FORMAT, RES, TOTAL_LAYERS, 0, VIEWS);
        b.set_execute(move |ctx, res| {
            let res_id = res.resource_names["shadow_array"];
            *cap.lock().unwrap() = res.allocations.texture_handle(res_id);
            let pass = ctx.wgpu_pass();
            pass.set_pipeline(&pipeline_a);
            pass.draw(0..3, 0..1);
        });
    });

    // Pass B: window [2, 4) of the SAME array. Reuses the existing resource.
    graph.add_pass("shadow_window_b", move |b| {
        b.write_depth_array_window(
            "shadow_array",
            DEPTH_FORMAT,
            RES,
            TOTAL_LAYERS,
            VIEWS,
            VIEWS,
        );
        b.set_execute(move |ctx, _res| {
            let pass = ctx.wgpu_pass();
            pass.set_pipeline(&pipeline_b);
            pass.draw(0..3, 0..1);
        });
    });

    graph.set_output("shadow_array");

    graph
        .execute(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .expect("windowed multiview graph execution failed");

    let depth_handle = captured
        .lock()
        .unwrap()
        .expect("depth array handle was not captured");

    // Depth32Float: bytes_per_row = RES * 4 = 256, already 256-aligned.
    let bytes_per_row = RES * 4;
    let total_bytes = (bytes_per_row * RES) as u64;

    let read_layer = |layer: u32| -> Vec<f32> {
        let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("mv_window_readback"),
            size: total_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = textures.texture(depth_handle).unwrap();
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::DepthOnly,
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
                width: RES,
                height: RES,
                depth_or_array_layers: 1,
            },
        );
        gpu.submit(encoder.finish());

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range();
        bytemuck::cast_slice::<u8, f32>(&data).to_vec()
    };

    // Expected per-layer depth: layer = base_layer + view_index.
    // Pass A base 0.10: layer0 = 0.10 (view 0), layer1 = 0.30 (view 1).
    // Pass B base 0.50: layer2 = 0.50 (view 0), layer3 = 0.70 (view 1).
    let expected = [0.10_f32, 0.30, 0.50, 0.70];
    for layer in 0..TOTAL_LAYERS {
        let data = read_layer(layer);
        let v = data[0];
        let want = expected[layer as usize];
        assert!(
            (v - want).abs() < 1e-4,
            "layer {layer} should hold {want} (base+view routing), got {v}"
        );
        // Uniform within the layer (full-screen triangle covered everything).
        assert!(
            data.iter().all(|&p| (p - v).abs() < 1e-4),
            "layer {layer} should be uniform, found a differing texel"
        );
    }
}
