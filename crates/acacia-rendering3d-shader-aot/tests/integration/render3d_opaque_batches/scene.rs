use super::{
    Aabb3D, AcaciaRenderer, App, AssetId, AuthoredMaterialStore, BufferStore, BufferUsages, Camera3D, CameraClearMode,
    CameraLens, Color, DefaultPlugins, DirectionalLight3D, Entity, FrameTarget, FrameTargetDescriptor, GpuDevice,
    Handle, InstanceData, InstanceRange, LitMaterial, LitPlugin, LodCrossfade, LodIndex, MATERIAL_FLAG_CLEARCOAT,
    MATERIAL_FLAG_SPECULAR, MATERIAL_FLAG_TRANSMISSION, Mat4, MaterialId, MaterialStore, Mesh, MeshRenderer,
    MeshVertexOverrideStore, PI, PbrMaterial, PbrPlugin, ProjectionType, Quat, RenderLayers, RenderPlugin3D, SIZE,
    SURFACE_VERTEX_STRIDE, ScreenSize, ShaderVariantCache, StaticInstanceBatch, StaticInstanceBatches,
    StaticInstanceOwner, StylizedMaterial, TextureStore, TextureUsages, UnlitMaterial, UnlitPlugin, Vec3,
    WorldTransform3D, Zeroable, authored_material_asset, loaded, opaque_shader_registry, shader_backend,
};
use acacia_core::Vector3;

pub(super) struct OpaqueScene {
    pub(super) app: App,
    pub(super) target: FrameTarget,
    pub(super) cube: Handle<Mesh>,
    pub(super) lod1_cube: Handle<Mesh>,
    pub(super) culled_unlit: Entity,
    pub(super) override_entity: Entity,
    pub(super) crossfade_entity: Entity,
}

pub(super) fn setup_opaque_scene(gpu: &GpuDevice) -> OpaqueScene {
    let shaders = acacia_shader_test_support::shared_library(&opaque_shader_registry(), shader_backend(gpu));
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderPlugin3D);
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(UnlitPlugin);
    app.add_plugin(LitPlugin);
    app.add_plugin(PbrPlugin);
    app.world.remove_resource::<acacia_loader::AssetServer>();
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    assert!(
        app.world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<RenderLayers>("RenderLayers");

    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .with_debug_readback()
        .with_usage(TextureUsages::COPY_DST)
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());

    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D::default()
            .with_projection_type(ProjectionType::Orthographic {
                left: -5.0,
                right: 5.0,
                bottom: -5.0,
                top: 5.0,
            })
            .with_lens(CameraLens {
                near_clip: 0.1,
                far_clip: 30.0,
                ..CameraLens::default()
            })
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color([0.05, 0.05, 0.08, 1.0]),
    );
    app.world.add_component(
        camera,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 10.0), Quat::from_rotation_y(PI), Vec3::ONE),
    );

    let light = app.world.spawn();
    app.world
        .add_component(light, DirectionalLight3D::default().with_intensity(40_000.0).unwrap());
    app.world.add_component(
        light,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 4.0, 8.0), Quat::from_rotation_x(-0.35), Vec3::ONE),
    );

    let cube = loaded(acacia_mesh::primitives::cube_mesh());
    let mut lod1_raw = acacia_mesh::primitives::cube_mesh();
    acacia_mesh::engine::positions_mut(&mut lod1_raw)
        .iter_mut()
        .for_each(|p| {
            p[0] *= 0.85;
            p[1] *= 0.85;
            p[2] *= 0.85;
        });
    let lod1_cube = loaded(lod1_raw);

    let spawn_tile = |world: &mut acacia_ecs::World, mesh: Handle<Mesh>, material: MaterialId, pos: Vec3| {
        let e = world.spawn();
        world.add_component(e, acacia_render3d::engine::mesh_filter_from_handle(mesh));
        world.add_component(
            e,
            MeshRenderer::default()
                .with_material(material.into())
                .with_shadow_casting_mode(acacia_core::ShadowCastingMode::Off),
        );
        world.add_component(
            e,
            acacia_ecs::engine::world_transform_3d(pos, Quat::IDENTITY, Vec3::splat(0.75)),
        );
        e
    };

    let unlit_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        unlit_mat,
        UnlitMaterial::default().with_base_color(Color::new(0.95, 0.25, 0.2, 1.0)),
    );
    // Two visible shared-mesh unlit entities plus one offscreen frustum-culled entity.
    let _u1 = spawn_tile(&mut app.world, cube.clone(), unlit_mat, Vec3::new(-3.2, 3.0, 0.0));
    let _u2 = spawn_tile(&mut app.world, cube.clone(), unlit_mat, Vec3::new(-1.6, 3.0, 0.0));
    let culled_unlit = spawn_tile(&mut app.world, cube.clone(), unlit_mat, Vec3::new(100.0, 100.0, 0.0));

    // Static instance batch (2 visible instances) sharing `unlit_mat`.
    let static_owner = StaticInstanceOwner {
        entity: app.world.spawn(),
        key: 0,
    };
    app.world.add_component(static_owner.entity, RenderLayers(1));
    let mut static_instances = Vec::new();
    for offset in [Vec3::new(0.0, 3.0, 0.0), Vec3::new(1.6, 3.0, 0.0)] {
        static_instances.push(InstanceData {
            model_matrix: (Mat4::from_translation(offset) * Mat4::from_scale(Vec3::splat(0.75))).to_cols_array_2d(),
            previous_model_matrix: (Mat4::from_translation(offset) * Mat4::from_scale(Vec3::splat(0.75)))
                .to_cols_array_2d(),
            bounds_center: offset.to_array(),
            bounds_radius: 1.0,
            gi_index: u32::MAX,
            ..InstanceData::zeroed()
        });
    }
    let mut static_batches = StaticInstanceBatches::new();
    static_batches.insert(
        static_owner,
        static_instances,
        vec![StaticInstanceBatch {
            mesh: cube.clone(),
            runtime_mesh: None,
            material: unlit_mat,
            range: InstanceRange { first: 0, count: 2 },
            bounds: Aabb3D::new(Vector3::new(-1.0, 2.0, -1.0), Vector3::new(3.0, 4.0, 1.0)),
            shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );
    app.world.insert_resource(static_batches);

    // Lit opaque cube.
    let lit_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        lit_mat,
        LitMaterial::default().with_base_color(Color::new(0.2, 0.45, 0.95, 1.0)),
    );
    let _lit = spawn_tile(&mut app.world, cube.clone(), lit_mat, Vec3::new(3.2, 3.0, 0.0));

    // PBR GBuffer opaque cube + LOD crossfade entity.
    let pbr_gbuffer_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        pbr_gbuffer_mat,
        PbrMaterial::default()
            .with_base_color(Color::new(0.85, 0.75, 0.25, 1.0))
            .with_metallic(0.1)
            .with_roughness(0.55),
    );
    let _pbr_gbuffer = spawn_tile(&mut app.world, cube.clone(), pbr_gbuffer_mat, Vec3::new(-3.2, 0.6, 0.0));

    let crossfade_entity = app.world.spawn();
    app.world.add_component(
        crossfade_entity,
        acacia_render3d::engine::mesh_filter_with_lod_meshes(
            acacia_render3d::engine::mesh_filter_from_handle(cube.clone()),
            vec![lod1_cube.clone()],
        ),
    );
    app.world.add_component(crossfade_entity, LodIndex(0));
    app.world.add_component(crossfade_entity, LodCrossfade(0.45));
    app.world.add_component(
        crossfade_entity,
        MeshRenderer::default()
            .with_material(pbr_gbuffer_mat.into())
            .with_shadow_casting_mode(acacia_core::ShadowCastingMode::Off),
    );
    app.world.add_component(
        crossfade_entity,
        acacia_ecs::engine::world_transform_3d(Vec3::new(-1.6, 0.6, 0.0), Quat::IDENTITY, Vec3::splat(0.75)),
    );

    // PBR Forward-extended (clearcoat + specular routes to both DepthNormalPrepass + ForwardOpaquePbr).
    let pbr_forward_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        pbr_forward_mat,
        PbrMaterial::default()
            .with_base_color(Color::new(0.8, 0.2, 0.75, 1.0))
            .with_clearcoat(acacia_material::Clearcoat {
                factor: 1.0,
                ..Default::default()
            })
            .with_sheen(acacia_material::Sheen {
                color: [0.6, 0.4, 0.7],
                ..Default::default()
            })
            .with_specular(acacia_material::Specular {
                factor: 0.5,
                ..Default::default()
            })
            .with_roughness(0.35)
            .with_lobe_flags(MATERIAL_FLAG_CLEARCOAT | MATERIAL_FLAG_SPECULAR),
    );
    let _pbr_forward = spawn_tile(&mut app.world, cube.clone(), pbr_forward_mat, Vec3::new(0.0, 0.6, 0.0));

    // Opaque backdrop behind transmissive cube + ForwardTransmissive PBR cube.
    let _backdrop = spawn_tile(&mut app.world, cube.clone(), unlit_mat, Vec3::new(1.6, 0.6, -2.5));
    let pbr_trans_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        pbr_trans_mat,
        PbrMaterial::default()
            .with_base_color(Color::new(0.25, 0.9, 0.95, 1.0))
            .with_transmission(acacia_material::Transmission {
                factor: 0.85,
                thickness: 0.4,
                ..Default::default()
            })
            .with_ior(1.5)
            .with_roughness(0.15)
            .with_lobe_flags(MATERIAL_FLAG_TRANSMISSION),
    );
    let _pbr_trans = spawn_tile(&mut app.world, cube.clone(), pbr_trans_mat, Vec3::new(1.6, 0.6, 0.0));

    // Stylized cube.
    let stylized_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        stylized_mat,
        StylizedMaterial::default().with_base_color(Color::new(0.95, 0.55, 0.15, 1.0)),
    );
    let _stylized = spawn_tile(&mut app.world, cube.clone(), stylized_mat, Vec3::new(3.2, 0.6, 0.0));

    // Authored opaque cube.
    let authored_mat = MaterialId(AssetId::new());
    app.world
        .resource_mut::<AuthoredMaterialStore>()
        .insert(authored_mat, authored_material_asset());
    let _authored = spawn_tile(&mut app.world, cube.clone(), authored_mat, Vec3::new(-2.0, -2.2, 0.0));

    // Vertex-override entity using Unlit material.
    let override_entity = spawn_tile(&mut app.world, cube.clone(), unlit_mat, Vec3::new(2.0, -2.2, 0.0));
    let override_bytes = acacia_mesh::engine::interleaved_vertex_data(&cube.get().unwrap());
    let override_vb = app.world.resource_mut::<BufferStore>().create_init(
        gpu,
        "test_override_vb",
        &override_bytes,
        BufferUsages::VERTEX | BufferUsages::STORAGE | BufferUsages::COPY_SRC,
    );
    assert!(override_bytes.len() as u64 >= SURFACE_VERTEX_STRIDE);
    let mut overrides = MeshVertexOverrideStore::new();
    overrides.insert(override_entity, override_vb);
    app.world.insert_resource(overrides);

    OpaqueScene {
        app,
        target,
        cube,
        lod1_cube,
        culled_unlit,
        override_entity,
        crossfade_entity,
    }
}
