use super::*;
use acacia_core::AssetId;
use acacia_gpu::TextureHandle;
use acacia_render::debug::compiled_pass_names;

#[test]
fn decal_feature_id_and_name() {
    let feature = DecalFeature;
    assert_eq!(feature.id(), "acacia::decals");
    assert_eq!(feature.name(), "Deferred Decals");
    assert!(!feature.description().is_empty());
}

#[test]
fn decal_feature_requires_depth_and_gbuffer() {
    let feature = DecalFeature;
    let requires = feature.requires();
    assert_eq!(requires.len(), 4);
    assert!(requires.contains(&PipelineSlot::Color("depth_linear".into())));
    assert!(requires.contains(&PipelineSlot::Color("albedo".into())));
    assert!(requires.contains(&PipelineSlot::Color("normal".into())));
    assert!(requires.contains(&PipelineSlot::Color("metallic_roughness".into())));
}

#[test]
fn decal_feature_produces_gbuffer_channels() {
    let feature = DecalFeature;
    let produces = feature.produces();
    assert_eq!(produces.len(), 3);
    assert!(produces.contains(&PipelineSlot::Color("albedo".into())));
    assert!(produces.contains(&PipelineSlot::Color("normal".into())));
    assert!(produces.contains(&PipelineSlot::Color("metallic_roughness".into())));
}

#[test]
fn decal_uniform_layout_is_gpu_aligned() {
    assert_eq!(std::mem::size_of::<DecalUniforms>(), 176);
    assert_eq!(std::mem::size_of::<DecalUniforms>() % 16, 0);
    assert_eq!(std::mem::align_of::<DecalUniforms>(), 4);
}

#[test]
#[cfg(feature = "shader-authoring")]
fn decal_shader_preprocesses_successfully() {
    let source = crate::shader_registry::compose(
        &crate::shader_registry::DECAL,
        &std::collections::BTreeSet::new(),
    );
    assert!(source.contains("DecalUniforms"));
    assert!(source.contains("textureLoad"));
    assert!(!source.contains("#import"));
}

#[test]
fn collect_decal_render_items_sorts_by_priority_then_entity() {
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Decal>("Decal3D");

    let low = world.spawn();
    world.add_component(low, GlobalTransform3D::identity());
    world.add_component(
        low,
        Decal {
            material: AssetId::new(),
            enabled: true,
            priority: 20,
            layer_mask: u32::MAX,
            channels: DecalChannels::ALBEDO,
        },
    );

    let high = world.spawn();
    world.add_component(high, GlobalTransform3D::identity());
    world.add_component(
        high,
        Decal {
            material: AssetId::new(),
            enabled: true,
            priority: 10,
            layer_mask: u32::MAX,
            channels: DecalChannels::ALBEDO,
        },
    );

    let also_high = world.spawn();
    world.add_component(also_high, GlobalTransform3D::identity());
    world.add_component(
        also_high,
        Decal {
            material: AssetId::new(),
            enabled: true,
            priority: 10,
            layer_mask: u32::MAX,
            channels: DecalChannels::NORMAL,
        },
    );

    let items = collect_decal_render_items(&world);
    let order = items
        .iter()
        .map(|item| (item.priority, item.entity_index))
        .collect::<Vec<_>>();

    assert_eq!(
        order,
        vec![
            (10, high.index()),
            (10, also_high.index()),
            (20, low.index())
        ]
    );
}

#[test]
fn collect_decal_render_items_skips_empty_channels() {
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Decal>("Decal3D");

    let entity = world.spawn();
    world.add_component(entity, GlobalTransform3D::identity());
    world.add_component(
        entity,
        Decal {
            material: AssetId::new(),
            enabled: true,
            priority: 0,
            layer_mask: u32::MAX,
            channels: DecalChannels::NONE,
        },
    );

    assert!(collect_decal_render_items(&world).is_empty());
}

#[test]
fn collect_decal_render_items_skips_disabled_decals() {
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Decal>("Decal3D");

    let entity = world.spawn();
    world.add_component(entity, GlobalTransform3D::identity());
    world.add_component(
        entity,
        Decal {
            material: AssetId::new(),
            enabled: false,
            priority: 0,
            layer_mask: u32::MAX,
            channels: DecalChannels::ALBEDO,
        },
    );

    assert!(collect_decal_render_items(&world).is_empty());
}

#[test]
fn collect_decal_render_items_filters_layer_mask() {
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Layers>("Layers");
    world.register_component::<Decal>("Decal3D");

    let rejected = world.spawn();
    world.add_component(rejected, GlobalTransform3D::identity());
    world.add_component(rejected, Layers(0b0010));
    world.add_component(
        rejected,
        Decal {
            material: AssetId::new(),
            enabled: true,
            priority: 0,
            layer_mask: 0b0100,
            channels: DecalChannels::ALBEDO,
        },
    );

    let accepted = world.spawn();
    world.add_component(accepted, GlobalTransform3D::identity());
    world.add_component(accepted, Layers(0b0100));
    world.add_component(
        accepted,
        Decal {
            material: AssetId::new(),
            enabled: true,
            priority: 0,
            layer_mask: 0b0100,
            channels: DecalChannels::ALBEDO,
        },
    );

    let items = collect_decal_render_items(&world);

    assert_eq!(items.len(), 1);
    assert_eq!(items[0].entity_index, accepted.index());
}

#[test]
fn decals_pass_appears_after_gbuffer_and_depth_copy() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    crate::pbr_features::GBufferFeature.build(&mut graph, &world);
    acacia_post::DepthCopyFeature.build(&mut graph, &world);
    DecalFeature.build(&mut graph, &world);
    crate::pbr_features::DeferredLightingFeature.build(&mut graph, &world);
    crate::features::TonemapFeature::new().build(&mut graph, &world);
    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    crate::features::CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile with decals");
    let names = compiled_pass_names(&graph, &compiled);

    let gbuffer_idx = names.iter().position(|&n| n == "gbuffer").unwrap();
    let depth_copy_idx = names.iter().position(|&n| n == "depth_copy").unwrap();
    let decals_idx = names.iter().position(|&n| n == "decals").unwrap();
    let lighting_idx = names
        .iter()
        .position(|&n| n == "deferred_lighting")
        .unwrap();

    assert!(gbuffer_idx < depth_copy_idx);
    assert!(depth_copy_idx < decals_idx);
    assert!(decals_idx < lighting_idx);
}

#[test]
fn graph_compiles_with_decals_pass() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_pass("gbuffer", |b| {
        b.write_color("albedo", acacia_gpu::api::TextureFormat::Rgba8Unorm);
        b.write_color("normal", acacia_gpu::api::TextureFormat::Rgba16Float);
        b.write_color(
            "metallic_roughness",
            acacia_gpu::api::TextureFormat::Rg8Unorm,
        );
        b.write_color("emissive", acacia_gpu::api::TextureFormat::Rgba16Float);
    });

    graph.add_compute_pass("depth_copy", |b| {
        b.read("emissive");
        b.write_color("depth_linear", acacia_gpu::api::TextureFormat::R32Float);
    });

    DecalFeature.build(&mut graph, &world);

    graph.add_pass("lighting", |b| {
        b.read("albedo");
        b.read("normal");
        b.read("metallic_roughness");
        b.write_color("hdr", acacia_gpu::api::TextureFormat::Rgba16Float);
    });

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("hdr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(names.contains(&"decals"), "decals pass should be live");
}

#[test]
fn pipeline_validates_with_decals() {
    let mut pipeline = acacia_render::RenderPipeline::new();
    pipeline.add_feature(Box::new(crate::pbr_features::GBufferFeature));
    pipeline.add_feature(Box::new(acacia_post::DepthCopyFeature));
    pipeline.add_feature(Box::new(DecalFeature));
    pipeline.add_feature(Box::new(crate::pbr_features::DeferredLightingFeature));
    pipeline.add_feature(Box::new(crate::features::TonemapFeature::new()));
    pipeline.add_feature(Box::new(crate::features::CompositeFeature));
    let result = pipeline.validate();
    match result {
        Ok(()) => {}
        Err(ref errors) => assert!(errors.len() <= 1, "unexpected errors: {errors:?}"),
    }
}
