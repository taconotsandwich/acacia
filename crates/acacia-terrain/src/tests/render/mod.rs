use super::*;

mod uniform_uses;
use crate::components::{StreamingConfig, Terrain3D};
use crate::data::TerrainData;
use crate::gpu_storage::TerrainGpuStorage;
use acacia_core::{AssetId, HeightmapFormat};
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use glam::UVec2;

#[test]
fn gbuffer_feature_advertises_correct_pipeline_slots() {
    let produces = AcaciaTerrainGBufferFeature.produces();
    assert!(produces.contains(&PipelineSlot::Color(resources::ALBEDO.into())));
    assert!(produces.contains(&PipelineSlot::Color(resources::NORMAL.into())));
    assert!(produces.contains(&PipelineSlot::Color(resources::METALLIC_ROUGHNESS.into())));
    assert!(produces.contains(&PipelineSlot::Color(resources::EMISSIVE.into())));
    assert!(produces.contains(&PipelineSlot::Color(resources::MODEL.into())));
    assert!(produces.contains(&PipelineSlot::Depth(resources::DEPTH.into())));
}

#[test]
fn gbuffer_feature_registers_pass_and_attachments() {
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings::default());
    let mut graph = RhiRenderGraph::new(1280, 720);
    acacia_render::engine::run_feature_passes(&AcaciaTerrainGBufferFeature, &mut graph, &world);
    assert!(graph.has_resource(resources::ALBEDO));
    assert!(graph.has_resource(resources::NORMAL));
    assert!(graph.has_resource(resources::METALLIC_ROUGHNESS));
    assert!(graph.has_resource(resources::EMISSIVE));
    assert!(graph.has_resource(resources::MODEL));
    assert!(graph.has_resource(resources::DEPTH));
}

#[test]
fn gbuffer_feature_reads_existing_depth_when_present() {
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings::default());
    let mut graph = RhiRenderGraph::new(1280, 720);
    graph.add_pass("stub_depth_writer", |builder| {
        builder.write_depth(resources::DEPTH, TextureFormat::Depth32Float);
        builder.set_execute(|_, _| {});
    });
    acacia_render::engine::run_feature_passes(&AcaciaTerrainGBufferFeature, &mut graph, &world);
    assert!(graph.has_resource(resources::DEPTH));
}

#[test]
fn shadow_feature_short_circuits_without_atlas() {
    let world = World::new();
    let mut graph = RhiRenderGraph::new(1280, 720);
    acacia_render::engine::run_feature_passes(&AcaciaTerrainShadowFeature, &mut graph, &world);
    assert!(!graph.has_resource(resources::SHADOW_ATLAS));
}

#[test]
fn shadow_feature_attaches_when_atlas_is_declared() {
    let world = World::new();
    let mut graph = RhiRenderGraph::new(1280, 720);
    graph.add_pass("stub_atlas_writer", |builder| {
        builder.write_depth_region(
            resources::SHADOW_ATLAS,
            TextureFormat::Depth32Float,
            acacia_rhi::Extent3d {
                width: 1024,
                height: 1024,
                depth_or_array_layers: 1,
            },
        );
        builder.set_execute(|_, _| {});
    });
    acacia_render::engine::run_feature_passes(&AcaciaTerrainShadowFeature, &mut graph, &world);
    assert!(graph.has_resource(resources::SHADOW_ATLAS));
    assert!(graph.pass_count() >= 2);
}

#[test]
fn shadow_feature_stays_live_before_the_atlas_is_sampled() {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("mesh_shadows", |b| {
        b.write_depth_region(
            resources::SHADOW_ATLAS,
            TextureFormat::Depth32Float,
            acacia_rhi::Extent3d {
                width: 128,
                height: 128,
                depth_or_array_layers: 1,
            },
        );
    });
    acacia_render::engine::run_feature_passes(&AcaciaTerrainShadowFeature, &mut graph, &World::new());
    graph.add_pass("lighting", |b| {
        b.read(resources::SHADOW_ATLAS);
        b.write_color("color", TextureFormat::Rgba8Unorm);
    });
    graph.set_output("color");
    let compiled = graph.compile().unwrap();
    assert_eq!(
        acacia_render::debug::compiled_pass_names(&graph, &compiled),
        ["mesh_shadows", TERRAIN_SHADOW_PASS, "lighting"]
    );
}

/// The passes of a graph whose one pass draws the frame target's output,
/// after the debug LOD feature built into it in `world`.
fn debug_lod_passes(world: &World) -> usize {
    let mut graph = RhiRenderGraph::new(1280, 720);
    graph.add_pass("stub_output_writer", |builder| {
        builder.write_color(FRAME_TARGET_GRAPH_OUTPUT, TextureFormat::Rgba8UnormSrgb);
        builder.set_execute(|_, _| {});
    });
    acacia_render::engine::run_feature_passes(&AcaciaTerrainDebugLodFeature, &mut graph, world);
    graph.pass_count()
}

#[test]
fn debug_lod_feature_respects_settings() {
    assert_eq!(debug_lod_passes(&World::new()), 1);

    let mut disabled = World::new();
    disabled.insert_resource(TerrainDebugSettings { lod_overlay: false });
    assert_eq!(debug_lod_passes(&disabled), 1);

    let mut enabled = World::new();
    enabled.insert_resource(TerrainDebugSettings { lod_overlay: true });
    enabled.insert_resource(acacia_render::FrameTarget::imported(
        acacia_render::FrameTargetKind::Test,
        acacia_gpu::GpuTextureId::PLACEHOLDER,
        1280,
        720,
        TextureFormat::Rgba8UnormSrgb,
    ));
    assert_eq!(debug_lod_passes(&enabled), 2);

    // Without an output to draw over, the overlay adds nothing.
    let mut graph = RhiRenderGraph::new(1280, 720);
    acacia_render::engine::run_feature_passes(&AcaciaTerrainDebugLodFeature, &mut graph, &enabled);
    assert_eq!(graph.pass_count(), 0);
}

#[test]
fn feature_ids_are_stable_and_distinct() {
    assert_eq!(AcaciaTerrainGBufferFeature.id(), "acacia::terrain_gbuffer");
    assert_eq!(AcaciaTerrainShadowFeature.id(), "acacia::terrain_shadow");
    assert_eq!(AcaciaTerrainDebugLodFeature.id(), "acacia::terrain_debug_lod");
    assert!(AcaciaTerrainGBufferFeature.is_active());
    assert!(AcaciaTerrainShadowFeature.is_active());
    assert!(AcaciaTerrainDebugLodFeature.is_active());

    let world = World::new();
    let shadow_view_proj = Mat4::IDENTITY;
    let shadow_frustum = frustum_for_pass(
        &world,
        TerrainPassKind::Shadow {
            center: Vec2::ZERO,
            uniform_use: TerrainUniformUse::Output,
            bias: acacia_rhi::DepthBiasState::default(),
        },
        Some(shadow_view_proj),
    )
    .expect("shadow matrix should produce a cascade frustum");
    assert_eq!(shadow_frustum, Frustum::from_view_proj(shadow_view_proj.to_script()));
    assert!(frustum_for_pass(&world, TerrainPassKind::GBuffer, None).is_none());
    assert!(frustum_for_pass(&world, TerrainPassKind::Debug(TextureFormat::Rgba8UnormSrgb), None).is_none());
}

#[test]
fn dynamic_offsets_round_up_to_backend_alignment() {
    assert_eq!(align_dynamic_offset(13, 0), 13);
    assert_eq!(align_dynamic_offset(13, 1), 13);
    assert_eq!(align_dynamic_offset(48, 256), 256);
    assert_eq!(align_dynamic_offset(257, 256), 512);
    assert_eq!(align_dynamic_offset(512, 256), 512);
    assert_eq!(align_dynamic_offset(49, 16), 64);
    assert_eq!(align_dynamic_offset(0, 256), 0);
}

#[test]
fn frame_uniform_reflects_default_render_settings() {
    let terrain = synthetic_terrain();
    let terrain_data = terrain.terrain_data.get().expect("data loaded");
    let frame = build_frame_uniform(
        &terrain,
        &terrain_data,
        &TerrainGpuStorage::new(),
        TerrainRenderSettings::default(),
        1.0,
        acacia_ecs::RenderLayers::DEFAULT.0,
    );
    assert_eq!(frame.enable_triplanar, 0);
    assert_eq!(frame.triplanar_threshold, 0.5);
    assert_eq!(frame.triplanar_sharpness, 4.0);
    assert_eq!(frame.debug_lod_overlay, 0);
    assert_eq!(frame.layer_mask, acacia_ecs::RenderLayers::DEFAULT.0);
}

#[test]
fn terrain_render_settings_propagate_to_frame_uniform() {
    let terrain = synthetic_terrain();
    let terrain_data = terrain.terrain_data.get().expect("data loaded");
    let custom_mask = (1u32 << 2) | (1u32 << 31);
    let frame = build_frame_uniform(
        &terrain,
        &terrain_data,
        &TerrainGpuStorage::new(),
        TerrainRenderSettings {
            enable_triplanar: true,
            triplanar_threshold: 0.25,
            triplanar_sharpness: 6.0,
            debug_lod_overlay: true,
        },
        1.0,
        custom_mask,
    );
    assert_eq!(frame.enable_triplanar, 1);
    assert_eq!(frame.triplanar_threshold, 0.25);
    assert_eq!(frame.triplanar_sharpness, 6.0);
    assert_eq!(frame.debug_lod_overlay, 1);
    assert_eq!(frame.layer_mask, custom_mask);
}

#[test]
fn terrain_layer_mask_defaults_and_reads_entity_component() {
    use acacia_ecs::RenderLayers;

    let mut world = World::new();
    world.register_component::<RenderLayers>("RenderLayers");
    let bare = world.spawn();
    assert_eq!(terrain_layer_mask(&world, bare), RenderLayers::DEFAULT.0);

    let custom = world.spawn();
    let high_mask = (1u32 << 2) | (1u32 << 31);
    world.add_component(custom, RenderLayers(high_mask));
    assert_eq!(terrain_layer_mask(&world, custom), high_mask);

    let empty = world.spawn();
    world.add_component(empty, RenderLayers(0));
    assert_eq!(terrain_layer_mask(&world, empty), 0);
}

#[test]
fn draws_only_an_enabled_terrain_on_an_active_entity() {
    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    let spawn = |world: &mut World| {
        let entity = world.spawn();
        world.add_component(entity, synthetic_terrain());
        world.add_component(entity, TerrainGpuStorage::new());
        entity
    };
    let drawn = spawn(&mut world);
    let disabled = spawn(&mut world);
    world.set_component_enabled::<Terrain3D>(disabled, false);
    let inactive = spawn(&mut world);
    world.set_active(inactive, false);
    let bare = world.spawn();
    world.add_component(bare, synthetic_terrain());

    assert_eq!(terrain_draw_entities(&world), vec![drawn]);
}

fn synthetic_terrain() -> Terrain3D {
    let data = TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        height_range: (-10.0, 250.0),
        heightmap_resolution: 65,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: 65,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tiles: std::collections::BTreeMap::new(),
    };
    let handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);
    Terrain3D {
        terrain_data: handle,
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        world_origin_xz: glam::Vec2::ZERO,
        streaming_config: StreamingConfig::default(),
        clipmap_levels: 6,
        clipmap_base_resolution: 64,
        collision_resolution: 0,
    }
}

#[test]
fn terrain_shadow_array_contribution_keeps_the_shared_producer_live() {
    use acacia_light3d::shadow::CascadeData;
    use acacia_light3d::{ShadowConfig, ShadowState};

    let config = ShadowConfig {
        atlas_size: 128,
        cascade_count: 2,
        ..Default::default()
    };
    let resolution = acacia_material::shadow_feature::cascade_array_resolution(&config, 2);
    let mut state = ShadowState::default();
    for index in 0..2 {
        state.cascades.push(CascadeData {
            view_proj: Mat4::IDENTITY,
            split_depth: (index + 1) as f32 * 10.0,
            viewport: [0, 0, resolution, resolution],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        });
    }
    let mut world = World::new();
    world.insert_resource(config);
    world.insert_resource(state);
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("mesh_atlas", |builder| {
        builder.write_depth_region(
            "shadow_atlas",
            TextureFormat::Depth32Float,
            acacia_rhi::Extent3d {
                width: 128,
                height: 128,
                depth_or_array_layers: 1,
            },
        );
    });
    graph.add_pass("mesh_cascades", |builder| {
        builder.write_depth_array("shadow_cascades", TextureFormat::Depth32Float, resolution, 2);
    });
    acacia_render::engine::run_feature_passes(&AcaciaTerrainShadowFeature, &mut graph, &world);
    graph.add_pass("lighting", |builder| {
        builder.read("shadow_atlas");
        builder.read("shadow_cascades");
        builder.write_color("color", TextureFormat::Rgba8Unorm);
    });
    graph.set_output("color");

    let compiled = graph.compile().expect("both shared shadow resources stay live");
    assert_eq!(
        acacia_render::debug::compiled_pass_names(&graph, &compiled),
        [
            "mesh_atlas",
            "mesh_cascades",
            "terrain_shadow_cascade_0",
            "terrain_shadow_cascade_1",
            "lighting",
        ]
    );
}

#[test]
fn terrain_shadow_local_contributions_run_in_the_shared_frame_graph() {
    use acacia_light3d::shadow::{
        LocalShadowData, LocalShadowKind, MAX_SPOT_SHADOWS, POINT_CUBE_ARRAY_LAYERS, POINT_SHADOW_FACE_COUNT,
        compute_point_cube_face_view_proj, compute_spot_light_view_proj,
    };
    use acacia_light3d::{ShadowConfig, ShadowState};

    let config = ShadowConfig {
        atlas_size: 128,
        ..Default::default()
    };
    let point_resolution = acacia_material::shadow_feature::point_cube_resolution(&config);
    let spot_resolution = acacia_material::shadow_feature::spot_array_resolution(&config);
    let mut state = ShadowState::default();
    let position = glam::Vec3::new(2048.0, 150.0, 150.0);
    for face_index in 0..POINT_SHADOW_FACE_COUNT {
        state.local_shadows.push(LocalShadowData {
            view_proj: compute_point_cube_face_view_proj(position, face_index, 500.0),
            world_position: position,
            viewport: [0, 0, point_resolution, point_resolution],
            uv_rect: [0.0; 4],
            light_index: 2,
            face_index,
            kind: LocalShadowKind::PointFace,
            point_cube_index: 1,
            spot_array_index: 0,
            bias: None,
        });
    }
    state.local_shadows.push(LocalShadowData {
        view_proj: compute_spot_light_view_proj(position, -glam::Vec3::Y, 1.0, 500.0),
        world_position: position,
        viewport: [0, 0, spot_resolution, spot_resolution],
        uv_rect: [2.0, 0.0, 0.0, 0.0],
        light_index: 3,
        face_index: 0,
        kind: LocalShadowKind::Spot,
        point_cube_index: 0,
        spot_array_index: 2,
        bias: None,
    });
    let mut world = World::new();
    world.insert_resource(config);
    world.insert_resource(state);
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("mesh_point", |builder| {
        builder.write_depth_array_window(
            "shadow_point_cubes",
            TextureFormat::Depth32Float,
            point_resolution,
            POINT_CUBE_ARRAY_LAYERS,
            POINT_SHADOW_FACE_COUNT,
            POINT_SHADOW_FACE_COUNT,
        );
    });
    graph.add_pass("mesh_spot", |builder| {
        builder.write_depth_array_layer(
            "shadow_spot_array",
            TextureFormat::Depth32Float,
            spot_resolution,
            MAX_SPOT_SHADOWS,
            2,
        );
    });
    acacia_render::engine::run_feature_frame_passes(&AcaciaTerrainShadowFeature, &mut graph, &world);
    graph.add_pass("lighting", |builder| {
        builder.read("shadow_point_cubes");
        builder.read("shadow_spot_array");
        builder.write_color("color", TextureFormat::Rgba8Unorm);
    });
    graph.set_output("color");

    let compiled = graph.compile().expect("shared local map producers stay live");
    let actual: Vec<String> = acacia_render::debug::compiled_pass_names(&graph, &compiled)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut expected = vec!["mesh_point".to_owned(), "mesh_spot".to_owned()];
    expected.extend((0..POINT_SHADOW_FACE_COUNT).map(|face| format!("terrain_shadow_point_1_face_{face}")));
    expected.push("terrain_shadow_spot_2".to_owned());
    expected.push("lighting".to_owned());
    let mut inventory = actual.clone();
    inventory.sort();
    expected.sort();
    assert_eq!(inventory, expected);
    let index = |name: &str| actual.iter().position(|pass| pass == name).unwrap();
    let lighting = index("lighting");
    let mut previous = index("mesh_point");
    for face in 0..POINT_SHADOW_FACE_COUNT {
        let current = index(&format!("terrain_shadow_point_1_face_{face}"));
        assert!(previous < current, "point contributors must retain their producer");
        previous = current;
    }
    assert!(previous < lighting);
    assert!(index("mesh_spot") < index("terrain_shadow_spot_2"));
    assert!(index("terrain_shadow_spot_2") < lighting);
    for _ in 0..2 {
        let mut output = RhiRenderGraph::new(64, 64);
        output.import_texture("shadow_point_cubes", acacia_gpu::GpuTextureId::PLACEHOLDER);
        output.import_texture("shadow_spot_array", acacia_gpu::GpuTextureId::PLACEHOLDER);
        acacia_render::engine::run_feature_passes(&AcaciaTerrainShadowFeature, &mut output, &world);
        assert_eq!(output.pass_count(), 0, "local maps must not be rebuilt by outputs");
    }
}

#[test]
fn terrain_ring_visibility_uses_world_offsets_once_for_translated_outputs() {
    let base_resolution = 64;
    for centre in [0.0, 2048.0, -2048.0] {
        let mut terrain = synthetic_terrain();
        terrain.world_origin_xz = Vec2::new(centre - 256.0, -256.0);
        let data = terrain.terrain_data.get().unwrap();
        let state = compute_clipmap_state(terrain.world_origin_xz + Vec2::splat(256.0), 1, base_resolution, 8.0);
        let ring = &state.rings[0];
        assert_eq!(ring.world_offset.x + 256.0, centre);
        assert_eq!(ring.world_offset.y + 256.0, 0.0);
        let eye = glam::Vec3::new(centre, 400.0, 0.0);
        let target = glam::Vec3::new(centre, 0.0, 0.0);
        let projection = glam::camera::rh::proj::directx::orthographic(-80.0, 80.0, -80.0, 80.0, 0.1, 1000.0);
        let frustum = Frustum::from_view_proj(
            (projection * glam::camera::rh::view::look_at_mat4(eye, target, glam::Vec3::Z)).to_script(),
        );
        assert!(
            draw::ring_in_frustum(&frustum, data.height_range, ring, base_resolution),
            "the real ring below this output must remain visible at centre={centre}"
        );
    }
}
