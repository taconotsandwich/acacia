use super::*;
use acacia_ecs::schedule::{ReadyExecutor, ReadyRoute};
use acacia_gpu as gpu;

use crate::timestamp_test_support as timestamp_support;

mod depth_array;

#[test]
fn timestamp_markers_bracket_recorded_packets_in_submission_order() {
    let fixture = timestamp_support::Fixture::new();
    let frame = TimestampFrame::new(gpu::TimestampQueryPool::new(&fixture.gpu, 2).unwrap());
    let pass_payloads = gpu::TimestampQueryPool::new(&fixture.gpu, 2).unwrap();
    let mut executor = ReadyExecutor::default();
    executor.prepare([2_u32, 0, 1].into_iter(), &[0, 0, 0]);
    executor.execute(
        &[vec![], vec![], vec![]],
        3,
        |_| ReadyRoute::Worker,
        |payload, _| {
            let mut encoder = fixture.gpu.create_command_encoder(&gpu::api::CommandEncoderDescriptor {
                label: Some("recorded pass payload"),
            });
            // Distinguishable commands let the existing timestamp mock observe
            // where each original pass packet lands relative to its two markers.
            pass_payloads.write_timestamp(&mut encoder, payload);
            encoder.finish()
        },
    );

    let names = ["shadow", "lighting", "untimed tail"];
    let packets: Vec<_> = executor
        .take_results()
        .enumerate()
        .flat_map(|(index, packet)| {
            frame
                .wrap_pass(&fixture.gpu, index, names[index], packet)
                .into_iter()
                .flatten()
        })
        .collect();
    assert_eq!(packets.len(), 7, "only two passes fit the timestamp pool");
    assert!(fixture.raw.state().submissions.is_empty());
    let submission = fixture.gpu.submit_ordered(packets).unwrap();

    let state = fixture.raw.state();
    assert_eq!(state.submissions.len(), 1);
    let markers = state.queries[0].0;
    let payloads = state.queries[1].0;
    assert_ne!(markers, payloads);
    assert_eq!(state.submissions[0].id, submission);
    assert_eq!(
        state.submissions[0].writes,
        [
            (markers, 0),
            (payloads, 2),
            (markers, 1),
            (markers, 2),
            (payloads, 0),
            (markers, 3),
            (payloads, 1),
        ],
        "stable pass order and timestamp slots must survive worker scheduling"
    );
    assert!(state.reads.is_empty());
    assert!(state.polls.is_empty());
    drop(state);
    fixture.assert_no_blocking_calls();
}

#[test]
fn minimal_clear_pass_executes() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("output"),
    );

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.import_texture("output", output_handle);
    graph.add_pass("clear", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });
    graph.set_output("output");

    let result = graph.execute(
        &gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(result.is_ok());
}

#[test]
fn compute_pass_executes() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("output"),
    );

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_compute_pass("compute", |b| {
        b.write_buffer("data", acacia_rhi::BufferUsages::STORAGE, 256);
        b.set_compute_execute(|_ctx, _res| {});
    });
    graph.add_pass("render", |b| {
        b.read_buffer("data");
        b.write_color("color", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("output", output_handle);
    graph.add_pass("final", |b| {
        b.read("color");
        b.write_to("output");
    });
    graph.set_output("output");

    let result = graph.execute(
        &gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(result.is_ok());
}

#[test]
fn msaa_color_pass_resolves_for_later_single_sample_pass() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("output"),
    );

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("geometry", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba8Unorm);
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
        b.set_execute(|_ctx, _res| {});
    });
    graph.import_texture("output", output_handle);
    graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });
    graph.set_output("output");

    let result = graph.execute(
        &gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(result.is_ok());
}

#[test]
fn msaa_color_pass_keeps_its_samples_for_a_later_pass_that_loads_them() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("output"),
    );

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("opaque", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba8Unorm);
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
        b.set_execute(|_ctx, _res| {});
    });
    // Like a skybox or transparent pass, it draws over the opaque samples,
    // testing against their depth, and resolves `hdr` again.
    graph.add_pass("overlay", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba8Unorm);
        b.read_depth("depth");
        b.set_execute(|_ctx, _res| {});
    });
    graph.import_texture("output", output_handle);
    graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });
    graph.set_output("output");

    graph
        .execute(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .unwrap_or_else(|error| panic!("the overlay loads the opaque samples: {error}"));
}

#[test]
fn two_pass_chain_executes_in_order() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("output"),
    );

    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    let sequence = Arc::new(AtomicU32::new(0));

    let mut graph = RhiRenderGraph::new(64, 64);

    let s1 = sequence.clone();
    graph.add_pass("first", |b| {
        b.write_color("intermediate", acacia_rhi::TextureFormat::Rgba8Unorm);
        b.set_execute(move |_ctx, _res| {
            assert_eq!(s1.fetch_add(1, Ordering::SeqCst), 0, "first pass ran out of order");
        });
    });

    let s2 = sequence.clone();
    graph.import_texture("output", output_handle);
    graph.add_pass("second", |b| {
        b.read("intermediate");
        b.write_to("output");
        b.set_execute(move |_ctx, _res| {
            assert_eq!(s2.fetch_add(1, Ordering::SeqCst), 1, "second pass ran out of order");
        });
    });
    graph.set_output("output");

    graph
        .execute(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .unwrap();
    assert_eq!(sequence.load(Ordering::SeqCst), 2);
}

#[test]
fn overdraw_uses_load_not_clear() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let width = 64u32;
    let height = 64u32;

    let output_handle = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::COPY_DST
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("output"),
    );

    let mut graph = RhiRenderGraph::new(width, height);
    graph.add_pass("tonemap", |b| {
        b.write_color("ldr", acacia_rhi::TextureFormat::Rgba8Unorm);
        b.set_execute(|_ctx, _res| {});
    });
    graph.add_pass("gizmos", |b| {
        b.write_color("ldr", acacia_rhi::TextureFormat::Rgba8Unorm);
        b.set_execute(|_ctx, _res| {});
    });
    graph.import_texture("output", output_handle);
    graph.add_pass("composite", |b| {
        b.read("ldr");
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });
    graph.set_output("output");

    let gizmos_pass = &graph.passes[1];
    let ldr_id = graph.resource_names["ldr"];
    assert!(
        gizmos_pass.reads.contains(&ldr_id),
        "gizmos should have implicit read on ldr"
    );
    assert!(
        gizmos_pass.color_outputs.contains(&ldr_id),
        "gizmos should write to ldr"
    );

    graph
        .execute(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .unwrap();

    let texture = textures.texture(output_handle).unwrap();
    let data = pollster::block_on(acacia_gpu::read_texture_rgba8(&gpu, texture, width, height));
    for (i, chunk) in data.chunks(4).enumerate() {
        assert_eq!(chunk, &[0, 0, 0, 255], "pixel {i}: expected black, got {:?}", chunk);
    }
}

#[test]
fn orphan_pass_callback_never_invoked() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("output"),
    );

    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let dead_called = Arc::new(AtomicBool::new(false));

    let mut graph = RhiRenderGraph::new(64, 64);

    graph.import_texture("output", output_handle);
    graph.add_pass("live", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });

    let dc = dead_called.clone();
    graph.add_pass("dead", |b| {
        b.write_color("nobody_reads_this", acacia_rhi::TextureFormat::Rgba8Unorm);
        b.set_execute(move |_ctx, _res| {
            dc.store(true, Ordering::SeqCst);
        });
    });
    graph.set_output("output");

    let result = graph.execute(
        &gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(matches!(
        result,
        Err(RenderGraphError::OrphanWriter { ref pass, ref resource })
            if pass == "dead" && resource == "nobody_reads_this"
    ));
    assert!(!dead_called.load(Ordering::SeqCst));
}

#[test]
fn failing_render_pass_reports_its_graph_pass_label() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("output"),
    );

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.import_texture("output", output_handle);
    graph.add_pass("unpipelined_draw", |b| {
        b.write_to("output");
        b.set_execute(|ctx, _res| {
            ctx.pass().draw(0..3, 0..1);
        });
    });
    graph.set_output("output");

    let error = graph
        .execute(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .expect_err("drawing without a pipeline must fail submission validation");
    let message = error.to_string();
    assert!(
        message.contains("render pass `unpipelined_draw`:"),
        "expected failing render pass label in `{message}`"
    );
}
