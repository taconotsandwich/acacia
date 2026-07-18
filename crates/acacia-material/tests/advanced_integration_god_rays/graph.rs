use super::*;

fn build_graph_with_volumetric_consumer(app: &App) -> RenderGraph {
    let pipeline = app.world.resource::<RenderPipeline>();

    let mut graph = RenderGraph::new(320, 180);
    let world = World::new();

    GBufferFeature.build(&mut graph, &world);

    // Volumetric_scatter reads light_buffer. Provide a producer for it so the
    // scatter pass is wired in.
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 4096);
    });

    pipeline.build_graph(&mut graph, &world);

    DeferredLightingFeature.build(&mut graph, &world);
    // Downstream consumer that reads volumetric_result. Without this the
    // volumetric chain would be culled by dead-pass elimination even when
    // the feature is enabled.
    graph.add_pass("volumetric_consumer", |b| {
        b.read("volumetric_result");
        b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
    });

    graph.set_output("hdr");
    graph
}

#[test]
fn volumetric_passes_present_when_enabled_with_consumer() {
    let mut app = App::new();
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            volumetric: Some(VolumetricConfig::default()),
            ..Default::default()
        },
    ));

    let graph = build_graph_with_volumetric_consumer(&app);
    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);

    assert!(
        names.contains(&"volumetric_scatter"),
        "volumetric_scatter missing from compiled graph: {names:?}"
    );
    assert!(
        names.contains(&"volumetric_integrate"),
        "volumetric_integrate missing from compiled graph: {names:?}"
    );

    let scatter_pos = names
        .iter()
        .position(|&n| n == "volumetric_scatter")
        .expect("scatter index");
    let integrate_pos = names
        .iter()
        .position(|&n| n == "volumetric_integrate")
        .expect("integrate index");
    assert!(
        scatter_pos < integrate_pos,
        "scatter ({scatter_pos}) must precede integrate ({integrate_pos}) in compiled order"
    );
}

#[test]
fn volumetric_config_stored_as_resource_when_enabled() {
    // The plugin contract: turning the volumetric option on stores the
    // VolumetricConfig as a world resource so runtime systems (e.g. the
    // future god-rays integration pass) can pick it up.
    let cfg = VolumetricConfig {
        density: 0.05,
        scattering: 0.7,
        absorption: 0.2,
        ..VolumetricConfig::default()
    };
    let mut app = App::new();
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            volumetric: Some(cfg.clone()),
            ..Default::default()
        },
    ));
    let stored = app
        .world
        .get_resource::<VolumetricConfig>()
        .expect("VolumetricConfig should be stored as a resource");
    assert!((stored.density - cfg.density).abs() < f32::EPSILON);
    assert!((stored.scattering - cfg.scattering).abs() < f32::EPSILON);
    assert!((stored.absorption - cfg.absorption).abs() < f32::EPSILON);
}

// -- GPU-driven god-rays property test ---------------------------------------
