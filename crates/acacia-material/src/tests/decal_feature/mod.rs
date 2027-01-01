use super::*;
use acacia_app::RenderLayerMask;
use acacia_core::{AssetId, AssetRef, Color, MaterialPipelineKind};
use acacia_gpu::GpuTextureId;
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::NativeRenderFeature;
use acacia_render::material::MaterialPropertyKind;
use acacia_render3d::engine::{apply_set, check_set_uniform, property_check};
use glam::Vec4;

#[test]
fn decal_feature_id_and_name() {
    let feature = AcaciaDecalFeature::new();
    assert_eq!(feature.id(), "acacia::decal");
    assert_eq!(feature.name(), "Decals");
    assert!(!feature.description().is_empty());
}

#[test]
fn decal_feature_requires_depth_and_gbuffer() {
    let feature = AcaciaDecalFeature::new();
    let requires = feature.requires();
    assert_eq!(requires.len(), 4);
    assert!(requires.contains(&PipelineSlot::Color("depth_linear".into())));
    assert!(requires.contains(&PipelineSlot::Color("albedo".into())));
    assert!(requires.contains(&PipelineSlot::Color("normal".into())));
    assert!(requires.contains(&PipelineSlot::Color("metallic_roughness".into())));
}

#[test]
fn decal_feature_produces_gbuffer_channels() {
    let feature = AcaciaDecalFeature::new();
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
    let source = crate::shader_registry::compose(&crate::shader_registry::DECAL, &std::collections::BTreeSet::new());
    assert!(source.contains("DecalUniforms"));
    assert!(source.contains("textureLoad"));
    assert!(!source.contains("#import"));
}

#[test]
fn collect_decal_render_items_sorts_by_priority_then_entity() {
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Decal>("Decal");

    let low = world.spawn();
    world.add_component(low, WorldTransform3D::identity());
    world.add_component(
        low,
        Decal::default()
            .with_material(AssetRef::new(AssetId::new()))
            .with_priority(20)
            .with_layer_mask(RenderLayerMask::ALL)
            .with_channels(DecalChannels::ALBEDO),
    );

    let high = world.spawn();
    world.add_component(high, WorldTransform3D::identity());
    world.add_component(
        high,
        Decal::default()
            .with_material(AssetRef::new(AssetId::new()))
            .with_priority(10)
            .with_layer_mask(RenderLayerMask::ALL)
            .with_channels(DecalChannels::ALBEDO),
    );

    let also_high = world.spawn();
    world.add_component(also_high, WorldTransform3D::identity());
    world.add_component(
        also_high,
        Decal::default()
            .with_material(AssetRef::new(AssetId::new()))
            .with_priority(10)
            .with_layer_mask(RenderLayerMask::ALL)
            .with_channels(DecalChannels::NORMAL),
    );

    let items = collect_decal_render_items(&world);
    let order = items
        .iter()
        .map(|item| (item.priority, item.entity_index))
        .collect::<Vec<_>>();

    assert_eq!(
        order,
        vec![(10, high.index()), (10, also_high.index()), (20, low.index())]
    );
}

#[test]
fn collect_decal_render_items_skips_empty_channels() {
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Decal>("Decal");

    let entity = world.spawn();
    world.add_component(entity, WorldTransform3D::identity());
    world.add_component(
        entity,
        Decal::default()
            .with_material(AssetRef::new(AssetId::new()))
            .with_priority(0)
            .with_layer_mask(RenderLayerMask::ALL)
            .with_channels(DecalChannels::NONE),
    );

    assert!(collect_decal_render_items(&world).is_empty());
}

#[test]
fn collect_decal_render_items_skips_disabled_decals() {
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Decal>("Decal");

    let entity = world.spawn();
    world.add_component(entity, WorldTransform3D::identity());
    world.add_component(
        entity,
        Decal::default()
            .with_material(AssetRef::new(AssetId::new()))
            .with_priority(0)
            .with_layer_mask(RenderLayerMask::ALL)
            .with_channels(DecalChannels::ALBEDO),
    );

    world.set_component_enabled::<Decal>(entity, false);

    assert!(collect_decal_render_items(&world).is_empty());
}

#[test]
fn collect_decal_render_items_filters_layer_mask() {
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<Decal>("Decal");

    let rejected = world.spawn();
    world.add_component(rejected, WorldTransform3D::identity());
    world.add_component(rejected, RenderLayers(0b0010));
    world.add_component(
        rejected,
        Decal::default()
            .with_material(AssetRef::new(AssetId::new()))
            .with_priority(0)
            .with_layer_mask(RenderLayerMask::new(0b0100))
            .with_channels(DecalChannels::ALBEDO),
    );

    let accepted = world.spawn();
    world.add_component(accepted, WorldTransform3D::identity());
    world.add_component(accepted, RenderLayers(0b0100));
    world.add_component(
        accepted,
        Decal::default()
            .with_material(AssetRef::new(AssetId::new()))
            .with_priority(0)
            .with_layer_mask(RenderLayerMask::new(0b0100))
            .with_channels(DecalChannels::ALBEDO),
    );

    let items = collect_decal_render_items(&world);

    assert_eq!(items.len(), 1);
    assert_eq!(items[0].entity_index, accepted.index());
}

#[test]
fn decals_pass_appears_after_gbuffer_and_depth_copy() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_render::engine::run_feature_passes(&crate::pbr_features::AcaciaGBufferFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&acacia_post::AcaciaDepthCopyFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaDecalFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&crate::pbr_features::AcaciaDeferredLightingFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&acacia_post::AcaciaTonemapFeature::new(), &mut graph, &world);
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&acacia_post::AcaciaCompositeFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile with decals");
    let names = compiled_pass_names(&graph, &compiled);

    let gbuffer_idx = names.iter().position(|&n| n == "gbuffer").unwrap();
    let depth_copy_idx = names.iter().position(|&n| n == "depth_copy").unwrap();
    let decals_idx = names.iter().position(|&n| n == "decals").unwrap();
    let lighting_idx = names.iter().position(|&n| n == "deferred_lighting").unwrap();

    assert!(gbuffer_idx < depth_copy_idx);
    assert!(depth_copy_idx < decals_idx);
    assert!(decals_idx < lighting_idx);
}

#[test]
fn graph_compiles_with_decals_pass() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_render::engine::run_feature_passes(&crate::pbr_features::AcaciaGBufferFeature, &mut graph, &world);

    graph.add_compute_pass("depth_copy", |b| {
        b.read("emissive");
        b.write_color("depth_linear", acacia_rhi::TextureFormat::R32Float);
    });

    acacia_render::engine::run_feature_passes(&AcaciaDecalFeature::new(), &mut graph, &world);

    graph.add_pass("lighting", |b| {
        b.read("albedo");
        b.read("normal");
        b.read("metallic_roughness");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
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
    let mut pipeline = acacia_render::AcaciaRenderer::new();
    pipeline.add_feature(Box::new(crate::pbr_features::AcaciaGBufferFeature));
    pipeline.add_feature(Box::new(acacia_post::AcaciaDepthCopyFeature));
    pipeline.add_feature(Box::new(AcaciaDecalFeature::new()));
    pipeline.add_feature(Box::new(crate::pbr_features::AcaciaDeferredLightingFeature));
    pipeline.add_feature(Box::new(acacia_post::AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
    let result = pipeline.validate();
    match result {
        Ok(()) => {}
        Err(ref errors) => assert!(errors.len() <= 1, "unexpected errors: {errors:?}"),
    }
}

/// Two decals sharing `material`, one overriding all four values a decal
/// reads, drawn after the material's layout is published.
fn decal_params(kind: MaterialPipelineKind, insert: impl FnOnce(&mut MaterialStore, MaterialId)) -> [DecalUniforms; 2] {
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<acacia_render3d::MeshRenderer>("MeshRenderer");
    world.register_component::<acacia_render3d::BillboardRenderer>("BillboardRenderer");
    world.register_component::<Decal>("Decal");
    acacia_render3d::engine::install_material_overrides(&mut world);
    let material = MaterialId(AssetId::new());
    let mut materials = MaterialStore::new();
    insert(&mut materials, material);
    world.insert_resource(materials);
    let entities = [10, 20].map(|priority| {
        let entity = world.spawn();
        world.insert(entity, WorldTransform3D::identity());
        world.insert(
            entity,
            Decal::default().with_material(material.into()).with_priority(priority),
        );
        entity
    });
    let mut overrides = MaterialOverrides::default();
    {
        let mut layouts = world.resource_mut::<MaterialBindingLayouts>();
        layouts.publish_builtin(material, kind, |_, _| [0; 4]);
        let color = [0.1f32, 0.2, 0.3, 0.4].map(f32::to_bits);
        for (key, property_kind, words) in [
            (pbr_material_keys::BASE_COLOR, MaterialPropertyKind::Color, color),
            (
                pbr_material_keys::METALLIC,
                MaterialPropertyKind::Float,
                [0.6f32.to_bits(), 0, 0, 0],
            ),
            (
                pbr_material_keys::ROUGHNESS,
                MaterialPropertyKind::Float,
                [0.7f32.to_bits(), 0, 0, 0],
            ),
            (
                pbr_material_keys::ALPHA_CUTOFF,
                MaterialPropertyKind::Float,
                [0.8f32.to_bits(), 0, 0, 0],
            ),
        ] {
            let Ok(property) = property_check(&layouts, material, key, property_kind) else {
                continue;
            };
            let write = check_set_uniform(&overrides, property, key, property_kind, words).unwrap();
            apply_set(&mut overrides, write);
        }
    }
    world.insert(entities[1], overrides);
    acacia_render3d::engine::bind_material_overrides(&mut world);
    let items = collect_decal_render_items(&world);
    [items[0].uniforms, items[1].uniforms]
}

#[test]
fn a_decal_draws_the_overrides_of_the_four_values_it_reads() {
    let [plain, overridden] = decal_params(MaterialPipelineKind::Pbr, |materials, id| {
        materials.insert(id, PbrMaterial::default().with_alpha_mode(AlphaMode::Cutoff(0.5)));
    });
    let light = Color::new(0.1, 0.2, 0.3, 0.4).to_linear().to_array();
    assert_eq!(overridden.base_color, light);
    assert_eq!(overridden.projection_normal[3], 0.4);
    assert_eq!(overridden.material, [0.6, 0.7, 0.8, 0.0]);
    let own = PbrMaterial::default();
    assert_eq!(plain.base_color, own.base_color.to_linear().to_array());
    assert_eq!(plain.material, [own.metallic, own.roughness, 0.5, 0.0]);

    let [plain, overridden] = decal_params(MaterialPipelineKind::Unlit, |materials, id| {
        materials.insert(id, UnlitMaterial::default());
    });
    assert_eq!(overridden.base_color, light);
    assert_eq!(
        overridden.material, plain.material,
        "a cutoff does nothing on a material that is not a cutout"
    );
}

#[test]
fn a_decal_draws_the_linear_light_of_its_materials_srgb_color() {
    let tint = Color::new(1.0, 0.5, 0.25, 0.5);
    let light = Vec4::new(1.0, 0.214_041_14, 0.050_876_09, 0.5);
    let [pbr, _] = decal_params(MaterialPipelineKind::Pbr, |materials, id| {
        materials.insert(id, PbrMaterial::default().with_base_color(tint));
    });
    let [unlit, _] = decal_params(MaterialPipelineKind::Unlit, |materials, id| {
        materials.insert(id, UnlitMaterial::default().with_base_color(tint));
    });
    for params in [pbr, unlit] {
        let drawn = Vec4::from_array(params.base_color);
        assert!(drawn.abs_diff_eq(light, 1e-6), "{drawn}");
        assert_eq!(params.projection_normal[3], 0.5);
    }
}
