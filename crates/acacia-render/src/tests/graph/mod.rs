use super::*;

#[test]
fn new_graph_is_empty() {
    let graph = RhiRenderGraph::new(1920, 1080);
    assert_eq!(graph.pass_count(), 0);
    assert_eq!(graph.resource_count(), 0);
    assert!(graph.output.is_none());
    assert_eq!(graph.sample_count(), 1);
}

#[test]
fn sample_count_accepts_supported_values() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.set_sample_count(4);
    assert_eq!(graph.sample_count(), 4);
}

#[test]
#[should_panic(expected = "sample_count must be one of 1, 2, 4, or 8")]
fn sample_count_rejects_unsupported_values() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.set_sample_count(3);
}

#[test]
fn add_pass_increments_count() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("test", |_| {});
    assert_eq!(graph.pass_count(), 1);
}

#[test]
fn try_add_pass_returns_error_and_rolls_back_existing_resource_edges() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);

    let err = graph
        .try_add_pass("bad", |builder| {
            builder.try_write_to("swapchain")?;
            builder.try_read("missing")?;
            Ok(())
        })
        .expect_err("setup error should be returned");

    assert!(matches!(err, RenderGraphError::ResourceNotFound(name) if name == "missing"));
    assert_eq!(graph.pass_count(), 0);
    assert_eq!(graph.resource_count(), 1);
    assert_eq!(graph.resources[0].writer, None);
    assert!(graph.resources[0].writers.is_empty());
    assert!(graph.resources[0].readers.is_empty());
}

#[test]
fn add_compute_pass_increments_count() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_compute_pass("test", |_| {});
    assert_eq!(graph.pass_count(), 1);
    assert_eq!(graph.passes[0].kind, PassKind::Compute);
}

#[test]
fn try_add_compute_pass_returns_error_and_rolls_back_new_resources() {
    let mut graph = RhiRenderGraph::new(1920, 1080);

    let err = graph
        .try_add_compute_pass("bad", |builder| {
            builder.try_write_buffer("data", BufferUsages::STORAGE, 1024)?;
            builder.try_write_buffer("data", BufferUsages::STORAGE, 2048)?;
            Ok(())
        })
        .expect_err("duplicate resource should fail setup");

    assert!(matches!(err, RenderGraphError::DuplicateResource(name) if name == "data"));
    assert_eq!(graph.pass_count(), 0);
    assert_eq!(graph.resource_count(), 0);
    assert!(!graph.has_resource("data"));
}

#[test]
fn a_failed_pass_setup_forgets_only_the_names_it_declared() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);

    graph
        .try_add_compute_pass("bad", |builder| {
            builder.try_write_buffer("data", BufferUsages::STORAGE, 1024)?;
            builder.try_read("missing")?;
            Ok(())
        })
        .expect_err("setup reading a missing resource fails");

    assert!(graph.has_resource("swapchain"));
    assert_eq!(graph.resource_id("swapchain"), Some(VirtualResourceId(0)));
    assert!(!graph.has_resource("data"));
    assert_eq!(graph.resource_id("data"), None);
}

#[test]
fn import_texture_creates_resource() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let id = graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    assert_eq!(graph.resource_count(), 1);
    assert_eq!(id, VirtualResourceId(0));
}

#[test]
fn imported_texture_is_the_handle_imported_under_a_name() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let handle = GpuTextureId::from_bits(0x0000_0001_0000_0007).unwrap();
    graph.import_texture("swapchain", handle);

    assert_eq!(graph.imported_texture("swapchain"), Some(handle));
    assert_eq!(graph.imported_texture("missing"), None);
}

#[test]
fn set_output_stores_resource() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.set_output("swapchain");
    assert_eq!(graph.output, Some(VirtualResourceId(0)));
}

#[test]
fn try_set_output_reports_missing_resource() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let err = graph
        .try_set_output("missing")
        .expect_err("missing output should be an error");
    assert!(matches!(err, RenderGraphError::ResourceNotFound(name) if name == "missing"));
}

#[test]
fn clear_resets_state() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("test", |builder| {
        builder.write_color("color", TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.set_output("swap");
    graph.clear();
    assert_eq!(graph.pass_count(), 0);
    assert_eq!(graph.resource_count(), 0);
    assert!(graph.output.is_none());
}

#[test]
fn taking_kept_textures_hands_over_what_the_last_run_kept_once() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let history = GpuTextureId::from_bits(0x0000_0001_0000_0003).unwrap();
    graph.kept_textures = vec![("history".to_string(), history)];

    assert_eq!(graph.take_kept_textures(), vec![("history".to_string(), history)]);
    assert!(graph.take_kept_textures().is_empty());
}

#[test]
fn set_viewport_updates_dimensions() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.set_viewport(3840, 2160);
    assert_eq!(graph.viewport_x, 0);
    assert_eq!(graph.viewport_y, 0);
    assert_eq!(graph.viewport_width, 3840);
    assert_eq!(graph.viewport_height, 2160);
}

#[test]
fn set_viewport_rect_updates_origin_and_dimensions() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.set_viewport_rect(120, 80, 640, 360);
    assert_eq!(graph.viewport_rect(), (120, 80, 640, 360));
}

#[test]
fn set_clear_color_updates_color_load_policy() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.set_clear_color(Color {
        r: 0.2,
        g: 0.3,
        b: 0.4,
        a: 1.0,
    });
    assert_eq!(
        graph.color_clear(),
        Some(Color {
            r: 0.2,
            g: 0.3,
            b: 0.4,
            a: 1.0,
        })
    );
    graph.set_color_load();
    assert_eq!(graph.color_clear(), None);
}

#[test]
fn a_graph_keeping_imported_textures_still_clears_its_own_targets() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let draw = graph.add_pass("draw", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
    });
    graph.import_texture("output", GpuTextureId::PLACEHOLDER);
    let composite = graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("output");
    });
    let (hdr, output) = (graph.resource_id("hdr").unwrap(), graph.resource_id("output").unwrap());
    graph.set_clear_color(Color::WHITE);

    assert_eq!(graph.color_load(composite, output), LoadOp::Clear(Color::WHITE));
    assert!(graph.clears_color("output"));
    graph.set_allocated_color_clear(Color::WHITE);
    assert_eq!(graph.color_load(draw, hdr), LoadOp::Clear(Color::WHITE));
    assert!(graph.clears_color("hdr"));
    assert_eq!(graph.color_load(composite, output), LoadOp::Load);
    assert!(!graph.clears_color("output"));
}

#[test]
fn set_depth_clear_updates_depth_policy() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    assert!(graph.clear_depth());
    graph.set_depth_clear(false);
    assert!(!graph.clear_depth());
}

#[test]
fn two_pass_read_write_chain() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("gbuffer", |builder| {
        builder.write_color("albedo", TextureFormat::Rgba8Unorm);
        builder.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.add_pass("lighting", |builder| {
        builder.read("albedo");
        builder.read("depth");
        builder.write_color("hdr", TextureFormat::Rgba16Float);
    });
    assert_eq!(graph.pass_count(), 2);
    assert_eq!(graph.resource_count(), 3); // albedo, depth, hdr
}

#[test]
#[should_panic(expected = "duplicate resource name")]
fn import_duplicate_name_panics() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
}

#[test]
fn try_import_duplicate_name_returns_error() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph
        .try_import_texture("swap", GpuTextureId::PLACEHOLDER)
        .expect("first import should succeed");
    let err = graph
        .try_import_texture("swap", GpuTextureId::PLACEHOLDER)
        .expect_err("duplicate import should be an error");
    assert!(matches!(err, RenderGraphError::DuplicateResource(name) if name == "swap"));
}

#[test]
fn full_spec_graph_construction() {
    let mut graph = RhiRenderGraph::new(1920, 1080);

    let _shadow_atlas = graph.import_texture("shadow_atlas", GpuTextureId::PLACEHOLDER);

    graph.add_pass("shadow_csm_0", |builder| {
        builder.write_depth("shadow_depth", TextureFormat::Depth32Float);
    });

    graph.add_pass("gbuffer", |builder| {
        builder.write_color("albedo", TextureFormat::Rgba8Unorm);
        builder.write_color("normal", TextureFormat::Rgba16Float);
        builder.write_depth("depth", TextureFormat::Depth32Float);
    });

    graph.add_compute_pass("light_cluster", |builder| {
        builder.read("depth");
        builder.write_buffer("light_clusters", BufferUsages::STORAGE, 65536);
    });

    graph.add_pass("lighting", |builder| {
        builder.read("albedo");
        builder.read("normal");
        builder.read("depth");
        builder.read("shadow_atlas");
        builder.read_buffer("light_clusters");
        builder.write_color("hdr", TextureFormat::Rgba16Float);
    });

    graph.add_pass("bloom_downsample", |builder| {
        builder.read("hdr");
        builder.write_color_scaled("bloom_result", TextureFormat::Rgba16Float, 0.5);
    });

    graph.add_pass("tonemap", |builder| {
        builder.read("hdr");
        builder.read("bloom_result");
        builder.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |builder| {
        builder.read("ldr");
        builder.write_to("swapchain");
    });

    graph.set_output("swapchain");

    assert_eq!(graph.pass_count(), 7);
    // shadow_atlas, shadow_depth, albedo, normal, depth, light_clusters,
    // hdr, bloom_result, ldr, swapchain = 10
    assert_eq!(graph.resource_count(), 10);
}

#[test]
fn camera_local_color_clears_preserve_imports_and_follow_explicit_policies() {
    use acacia_rhi::LoadOp;

    let mut graph = RhiRenderGraph::new(64, 64);
    let imported = graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.set_allocated_color_clear(Color::BLACK);
    let first = graph.add_pass("camera", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
    });
    let hdr = graph.resource_names["hdr"];
    let output = graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("swapchain");
    });
    assert_eq!(graph.color_load(first, hdr), LoadOp::Clear(Color::BLACK));
    assert_eq!(graph.color_load(output, imported), LoadOp::Load);

    graph.set_clear_color(Color::WHITE);
    assert_eq!(graph.color_load(first, hdr), LoadOp::Clear(Color::WHITE));

    let explicit = graph.add_pass("explicit", |b| {
        b.write_color_with_clear("normal", TextureFormat::Rgba16Float, Color::TRANSPARENT);
    });
    let normal = graph.resource_names["normal"];
    assert_eq!(graph.color_load(explicit, normal), LoadOp::Clear(Color::TRANSPARENT));
    let overlay = graph.add_pass("overlay", |b| {
        b.write_color_with_clear("normal", TextureFormat::Rgba16Float, Color::BLACK);
    });
    assert_eq!(graph.color_load(overlay, normal), LoadOp::Load);

    graph.set_color_load();
    assert_eq!(graph.color_load(first, hdr), LoadOp::Load);
    assert_eq!(graph.color_load(output, imported), LoadOp::Load);
}

#[test]
fn imported_and_fresh_attachment_loads_follow_reads_and_explicit_clears() {
    use acacia_rhi::LoadOp;

    let mut graph = RhiRenderGraph::new(32, 32);
    graph.set_allocated_color_clear(Color::BLACK);
    graph.set_depth_clear(false);
    let color = graph.import_texture("persistent_color", GpuTextureId::PLACEHOLDER);
    let depth = graph.import_texture("persistent_depth", GpuTextureId::PLACEHOLDER);
    let explicit_color = graph.import_texture("explicit_color", GpuTextureId::PLACEHOLDER);
    let first = graph.add_pass("first", |b| {
        b.write_to("persistent_color");
        b.write_depth("persistent_depth", TextureFormat::Depth32Float);
    });
    let fresh = graph.add_pass("fresh", |b| {
        b.write_color("normal", TextureFormat::Rgba16Float);
        b.write_depth("fresh_depth", TextureFormat::Depth32Float);
    });
    let normal = graph.resource_names["normal"];
    let fresh_depth = graph.resource_names["fresh_depth"];
    assert_eq!(graph.color_load(first, color), LoadOp::Load);
    assert_eq!(graph.depth_load(first, depth), LoadOp::Load);
    assert_eq!(graph.color_load(fresh, normal), LoadOp::Clear(Color::BLACK));
    assert_eq!(graph.depth_load(fresh, fresh_depth), LoadOp::Clear(1.0));

    let later = graph.add_pass("same_frame_readers", |b| {
        b.write_to("persistent_color");
        b.write_color("normal", TextureFormat::Rgba16Float);
        b.write_depth("fresh_depth", TextureFormat::Depth32Float);
    });
    assert_eq!(graph.color_load(later, color), LoadOp::Load);
    assert_eq!(graph.color_load(later, normal), LoadOp::Load);
    assert_eq!(graph.depth_load(later, fresh_depth), LoadOp::Load);
    let named_clear = graph.add_pass("named_import_clear", |b| {
        b.write_color_with_clear("explicit_color", TextureFormat::Rgba16Float, Color::WHITE);
    });
    assert_eq!(graph.color_load(named_clear, explicit_color), LoadOp::Load);
    let reset = graph.add_pass("explicit_import_reset", |b| {
        b.write_to("persistent_color");
        b.read_depth("persistent_depth");
    });
    graph.passes[reset.0 as usize].clear_depth = true;
    assert_eq!(graph.color_load(reset, color), LoadOp::Load);
    assert_eq!(graph.depth_load(reset, depth), LoadOp::Load);
    let read_after_reset = graph.add_pass("read_after_reset", |b| {
        b.write_to("persistent_color");
        b.read_depth("persistent_depth");
    });
    assert_eq!(graph.color_load(read_after_reset, color), LoadOp::Load);
    assert_eq!(graph.depth_load(read_after_reset, depth), LoadOp::Load);
    graph.set_depth_clear(true);
    assert_eq!(graph.depth_load(first, depth), LoadOp::Clear(1.0));
    assert_eq!(graph.depth_load(read_after_reset, depth), LoadOp::Load);
}
