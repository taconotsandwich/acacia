use super::*;

fn test_graph() -> RenderGraph {
    RenderGraph::new(1920, 1080)
}

#[test]
fn write_color_creates_resource() {
    let mut graph = test_graph();
    graph.add_pass("test", |builder| {
        builder.write_color("albedo", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    assert_eq!(graph.resource_count(), 1);
}

#[test]
fn write_depth_creates_resource() {
    let mut graph = test_graph();
    graph.add_pass("test", |builder| {
        builder.write_depth("depth", acacia_gpu::TextureFormat::Depth32Float);
    });
    assert_eq!(graph.resource_count(), 1);
}

#[test]
fn write_color_scaled_creates_resource() {
    let mut graph = test_graph();
    graph.add_pass("test", |builder| {
        builder.write_color_scaled("bloom", acacia_gpu::TextureFormat::Rgba16Float, 0.5);
    });
    assert_eq!(graph.resource_count(), 1);
    match &graph.resources[0].desc {
        VirtualResourceDesc::Texture { sizing, .. } => {
            assert_eq!(*sizing, ResourceSizing::ViewportRelative(0.5));
        }
        _ => panic!("expected Texture"),
    }
}

#[test]
fn write_color_fixed_creates_resource() {
    let mut graph = test_graph();
    graph.add_pass("test", |builder| {
        builder.write_color_fixed(
            "shadow",
            acacia_gpu::TextureFormat::Depth32Float,
            2048,
            2048,
        );
    });
    match &graph.resources[0].desc {
        VirtualResourceDesc::Texture { sizing, .. } => {
            assert_eq!(
                *sizing,
                ResourceSizing::Fixed {
                    width: 2048,
                    height: 2048
                }
            );
        }
        _ => panic!("expected Texture"),
    }
}

#[test]
fn write_color_with_clear_records_the_clear_for_that_output_only() {
    let mut graph = test_graph();
    graph.add_pass("test", |builder| {
        builder.write_color_with_clear(
            "sprite_color",
            acacia_gpu::TextureFormat::Rgba16Float,
            acacia_gpu::Color::TRANSPARENT,
        );
        builder.write_color("frame", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    assert_eq!(
        graph.passes[0].color_clear(VirtualResourceId(0)),
        Some(acacia_gpu::Color::TRANSPARENT)
    );
    assert_eq!(graph.passes[0].color_clear(VirtualResourceId(1)), None);
}

#[test]
fn read_links_resource_to_pass() {
    let mut graph = test_graph();
    graph.add_pass("writer", |builder| {
        builder.write_color("color", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("reader", |builder| {
        builder.read("color");
    });
    let readers = &graph.resources[0].readers;
    assert_eq!(readers.len(), 1);
    assert_eq!(readers[0], PassId(1));
}

#[test]
fn try_read_reports_missing_resource() {
    let mut graph = test_graph();
    graph.add_pass("reader", |builder| {
        let err = builder
            .try_read("missing")
            .expect_err("missing resource should be an error");
        assert!(matches!(err, RenderGraphError::ResourceNotFound(name) if name == "missing"));
    });
}

#[test]
fn write_buffer_creates_buffer_resource() {
    let mut graph = test_graph();
    graph.add_compute_pass("cluster", |builder| {
        builder.write_buffer("clusters", acacia_gpu::BufferUsages::STORAGE, 4096);
    });
    assert_eq!(graph.resource_count(), 1);
    match &graph.resources[0].desc {
        VirtualResourceDesc::Buffer { usage, size } => {
            assert!(usage.contains(acacia_gpu::BufferUsages::STORAGE));
            assert_eq!(*size, 4096);
        }
        _ => panic!("expected Buffer"),
    }
}

#[test]
fn try_write_buffer_reports_duplicate_resource() {
    let mut graph = test_graph();
    graph.add_compute_pass("writer", |builder| {
        builder
            .try_write_buffer("data", acacia_gpu::BufferUsages::STORAGE, 1024)
            .expect("first write should succeed");
        let err = builder
            .try_write_buffer("data", acacia_gpu::BufferUsages::STORAGE, 1024)
            .expect_err("duplicate write should be an error");
        assert!(matches!(err, RenderGraphError::DuplicateResource(name) if name == "data"));
    });
}

#[test]
fn read_buffer_links_resource() {
    let mut graph = test_graph();
    graph.add_compute_pass("writer", |builder| {
        builder.write_buffer("data", acacia_gpu::BufferUsages::STORAGE, 1024);
    });
    graph.add_pass("reader", |builder| {
        builder.read_buffer("data");
    });
    let pass = &graph.passes[1];
    assert_eq!(pass.buffer_reads.len(), 1);
}

#[test]
fn write_to_existing_resource() {
    let mut graph = test_graph();
    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    graph.add_pass("composite", |builder| {
        builder.write_to("swapchain");
    });
    assert_eq!(graph.resources[0].writer, Some(PassId(0)));
}

#[test]
fn try_write_to_reports_missing_resource() {
    let mut graph = test_graph();
    graph.add_pass("composite", |builder| {
        let err = builder
            .try_write_to("swapchain")
            .expect_err("missing target should be an error");
        assert!(matches!(err, RenderGraphError::ResourceNotFound(name) if name == "swapchain"));
    });
}

#[test]
fn write_color_to_existing_creates_ordering_dependency() {
    let mut graph = test_graph();
    graph.add_pass("tonemap", |builder| {
        builder.write_color("ldr", acacia_gpu::TextureFormat::Rgba8UnormSrgb);
    });
    graph.add_pass("gizmos", |builder| {
        builder.write_color("ldr", acacia_gpu::TextureFormat::Rgba8UnormSrgb);
    });
    // gizmos should have an implicit read on ldr for ordering
    let gizmos_reads = &graph.passes[1].reads;
    assert_eq!(gizmos_reads.len(), 1);
    // ldr's writer should now be gizmos
    assert_eq!(graph.resources[0].writer, Some(PassId(1)));
}

#[test]
fn write_to_cleared_preserves_writer_chain_without_reading() {
    let mut graph = test_graph();
    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    graph.add_pass("composite", |builder| {
        builder.write_to("swapchain");
    });
    graph.add_pass("clear_overlay_base", |builder| {
        builder.write_to_cleared("swapchain");
    });

    assert_eq!(graph.resources[0].writers, vec![PassId(0), PassId(1)]);
    assert!(graph.passes[1].reads.is_empty());
    assert_eq!(graph.resources[0].writer, Some(PassId(1)));
}

#[test]
fn depth_array_windows_join_the_writer_chain_without_reading() {
    let mut graph = test_graph();
    for base_layer in [0, 6] {
        graph.add_pass(&format!("window_{base_layer}"), |builder| {
            builder.write_depth_array_window(
                "point_cubes",
                acacia_gpu::TextureFormat::Depth32Float,
                64,
                12,
                base_layer,
                6,
            );
        });
    }

    assert_eq!(graph.resources[0].writers, vec![PassId(0), PassId(1)]);
    assert!(graph.passes[1].reads.is_empty());
    assert_eq!(graph.resources[0].writer, Some(PassId(1)));
}

#[test]
fn set_execute_stores_render_callback() {
    let mut graph = test_graph();
    graph.add_pass("test", |builder| {
        builder.set_execute(|_ctx, _res| {});
    });
    assert!(graph.render_callbacks.contains_key(&PassId(0)));
}

#[test]
fn set_compute_execute_stores_compute_callback() {
    let mut graph = test_graph();
    graph.add_compute_pass("test", |builder| {
        builder.set_compute_execute(|_ctx, _res| {});
    });
    assert!(graph.compute_callbacks.contains_key(&PassId(0)));
}

#[test]
#[should_panic(expected = "duplicate resource name")]
fn duplicate_buffer_name_panics() {
    let mut graph = test_graph();
    graph.add_compute_pass("a", |builder| {
        builder.write_buffer("data", acacia_gpu::BufferUsages::STORAGE, 1024);
    });
    graph.add_compute_pass("b", |builder| {
        builder.write_buffer("data", acacia_gpu::BufferUsages::STORAGE, 2048);
    });
}

#[test]
#[should_panic(expected = "not found in graph")]
fn read_nonexistent_resource_panics() {
    let mut graph = test_graph();
    graph.add_pass("test", |builder| {
        builder.read("does_not_exist");
    });
}

#[test]
fn a_depth_array_layer_joins_the_writer_chain_without_reading() {
    let mut graph = test_graph();
    for layer in [0, 1] {
        graph.add_pass(&format!("layer_{layer}"), |builder| {
            builder.write_depth_array_layer(
                "spots",
                acacia_gpu::TextureFormat::Depth32Float,
                64,
                2,
                layer,
            );
        });
    }
    assert_eq!(graph.resources[0].writers, vec![PassId(0), PassId(1)]);
    assert!(graph.passes[1].reads.is_empty());
    assert_eq!(graph.passes[1].depth_layer, Some(1));
    assert!(graph.passes[1].multiview.is_none());
}

#[test]
fn whole_array_and_layer_depth_writers_preserve_their_distinct_read_contracts() {
    let mut graph = test_graph();
    for name in ["first", "whole_contribution"] {
        graph.add_pass(name, |builder| {
            builder.write_depth_array("shared", acacia_gpu::TextureFormat::Depth32Float, 16, 2);
            if name == "first" {
                builder.clear_depth_attachment();
            }
            builder.set_multiview(2);
        });
    }
    graph.add_pass("replace_layer", |builder| {
        builder.write_depth_array_layer(
            "shared",
            acacia_gpu::TextureFormat::Depth32Float,
            16,
            2,
            0,
        );
    });
    graph.add_pass("contribute_layer", |builder| {
        builder.read_depth("shared");
        builder.write_depth_array_layer(
            "shared",
            acacia_gpu::TextureFormat::Depth32Float,
            16,
            2,
            1,
        );
    });
    let resource = graph.resource_id("shared").unwrap();
    assert_eq!(
        graph.resources[0].writers,
        vec![PassId(0), PassId(1), PassId(2), PassId(3)]
    );
    assert!(graph.passes[0].reads.is_empty());
    assert_eq!(graph.passes[1].reads, vec![resource]);
    assert!(graph.passes[2].reads.is_empty());
    assert_eq!(graph.passes[3].reads, vec![resource]);
    assert_eq!(graph.passes[2].depth_layer, Some(0));
    assert_eq!(graph.passes[3].depth_layer, Some(1));
    assert_eq!(
        graph.depth_load(PassId(0), resource),
        acacia_gpu::LoadOp::Clear(1.0)
    );
    assert_eq!(
        graph.depth_load(PassId(1), resource),
        acacia_gpu::LoadOp::Load
    );
    assert_eq!(
        graph.depth_load(PassId(2), resource),
        acacia_gpu::LoadOp::Clear(1.0)
    );
    assert_eq!(
        graph.depth_load(PassId(3), resource),
        acacia_gpu::LoadOp::Load
    );
    graph.passes[3].clear_depth = true;
    assert_eq!(
        graph.depth_load(PassId(3), resource),
        acacia_gpu::LoadOp::Clear(1.0)
    );
    graph.set_output("shared");
    let compiled = graph
        .compile()
        .expect("all four writers must remain in the same ordered chain");
    assert_eq!(
        compiled.pass_order,
        vec![PassId(0), PassId(1), PassId(2), PassId(3)]
    );
}
