use super::*;
use crate::{LitMaterial, PbrMaterial, StylizedMaterial, UnlitMaterial};
use acacia_core::{Aabb3D, AssetId};
use acacia_ecs::{IntoSystem, System};
use acacia_render3d::{
    InstanceData, InstanceRange, InstanceTable, StaticInstanceBatch, StaticInstanceBatches, StaticInstanceOwner,
    create_instance_table_layout, install_instance_table, sync_instance_table,
};
use bytemuck::Zeroable;

const CROSSFADE: f32 = 0.25;

fn placeholder_mesh(index_count: u32) -> GpuMesh {
    GpuMesh {
        vertex_buffer: GpuBufferId::PLACEHOLDER,
        index_buffer: GpuBufferId::PLACEHOLDER,
        vertex_count: 1,
        index_count,
        vertex_format: acacia_mesh::MeshVertexAttributes::Position,
        has_lightmap_uvs: false,
    }
}

fn builtin(pipeline_kind: MaterialPipelineKind) -> PreparedRendererMaterial {
    PreparedRendererMaterial::Builtin(PreparedMaterialDraw {
        pipeline_override: None,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            GpuBindGroupId::PLACEHOLDER,
        ),
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind,
        shader: crate::draw::DrawShader::Builtin,
        material_passes: MaterialPassMask::FORWARD,
        list: DrawListKind::Lit,
        double_sided: false,
    })
}

fn emit(prepared: PreparedRendererMaterial, draw_lists: &mut DrawLists, visible: bool) -> PreparedDrawEmit<'_> {
    PreparedDrawEmit {
        entity: Entity::new(4, 0),
        meta: DrawMeta {
            material_id: MaterialId(AssetId::NIL),
            shadow_casting_mode: acacia_core::ShadowCastingMode::On,
            sort_layer: 0,
            sort_order: 0,
        },
        prepared,
        gpu_mesh: placeholder_mesh(30),
        vertex_buffer_override: None,
        previous_vertex_buffer: None,
        moving: false,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        slot: 0,
        crossfade: true,
        visible,
        draw_lists,
        shadow_casters: None,
    }
}

fn incoming() -> IncomingLod {
    IncomingLod {
        gpu_mesh: placeholder_mesh(60),
        bounds_center: Vec3::Y,
        bounds_radius: 2.0,
        crossfade: CROSSFADE,
    }
}

/// `(entity, index count, signed dither factor, crossfade variant)` of each
/// draw, ordered by entity and then by level.
fn lod_draws(draws: &[DrawCommand]) -> Vec<(u32, u32, f32, bool)> {
    let mut draws: Vec<_> = draws
        .iter()
        .map(|draw| {
            (
                draw.entity_index,
                draw.gpu_mesh.index_count,
                draw.lod_fade,
                draw.crossfade,
            )
        })
        .collect();
    draws.sort_by_key(|&(entity, index_count, ..)| (entity, index_count));
    draws
}

#[test]
fn a_graph_pipeline_without_lod_dithering_uses_only_the_current_mesh() {
    let mut prepared = builtin(MaterialPipelineKind::Pbr);
    let PreparedRendererMaterial::Builtin(draw) = &mut prepared else {
        unreachable!()
    };
    let pipeline = acacia_gpu::GpuRenderPipelineId::from_parts(1, 1).unwrap();
    draw.pipeline_override = Some(pipeline);
    let mut lists = DrawLists::new();
    emit_lod_draws(emit(prepared, &mut lists, true), Some(incoming()));
    assert_eq!(lod_draws(&lists.lit), [(4, 30, 0.0, true)]);
    assert_eq!(lists.lit[0].pipeline_override, Some(pipeline));
}

#[test]
fn a_dithering_material_draws_both_levels_with_complementary_factors() {
    for kind in [
        MaterialPipelineKind::Lit,
        MaterialPipelineKind::Stylized,
        MaterialPipelineKind::Pbr,
    ] {
        let mut draw_lists = DrawLists::new();
        emit_lod_draws(emit(builtin(kind), &mut draw_lists, true), Some(incoming()));
        assert_eq!(
            lod_draws(&draw_lists.lit),
            [(4, 30, CROSSFADE, true), (4, 60, -CROSSFADE, true)],
            "{kind:?}"
        );
        assert_eq!(draw_lists.lit[1].bounds_center, Vec3::Y);
        assert_eq!(draw_lists.lit[1].bounds_radius, 2.0);
    }
}

#[test]
fn a_material_that_does_not_dither_draws_only_its_current_level() {
    let mut draw_lists = DrawLists::new();
    emit_lod_draws(
        emit(builtin(MaterialPipelineKind::Unlit), &mut draw_lists, true),
        Some(incoming()),
    );
    assert_eq!(lod_draws(&draw_lists.lit), [(4, 30, 0.0, true)]);
}

#[test]
fn a_draw_outside_a_crossfade_or_out_of_view_dithers_nothing() {
    let mut draw_lists = DrawLists::new();
    emit_prepared_draw(emit(builtin(MaterialPipelineKind::Lit), &mut draw_lists, true));
    assert_eq!(lod_draws(&draw_lists.lit), [(4, 30, 0.0, true)]);

    let mut hidden = DrawLists::new();
    emit_lod_draws(
        emit(builtin(MaterialPipelineKind::Lit), &mut hidden, false),
        Some(incoming()),
    );
    assert!(hidden.lit.is_empty());
}

/// The entities of [`lod_world`], each with a `LodIndex`, a `LodCrossfade`,
/// a primary mesh of 3 indices and LOD meshes of 30 and 60 indices unless
/// noted: level 0 draws the primary mesh, levels 1 and 2 the LOD meshes.
struct LodScene {
    world: World,
    /// Lit, at level 0, crossfading toward level 1.
    crossfading: Entity,
    /// Lit, at level 1, crossfading toward level 2.
    fading_out: Entity,
    /// Lit, at level 0, outside a crossfade.
    settled: Entity,
    /// Unlit, crossfading.
    unlit: Entity,
    /// Lit, at level 1, crossfading, with deformed vertices of its primary
    /// mesh.
    deformed: Entity,
    /// Lit, crossfading at its last level.
    coarsest: Entity,
    /// Lit, at level 1, crossfading into a level still loading.
    loading: Entity,
    /// Owner of a lit static instance batch.
    static_owner: Entity,
}

/// A world with the GPU resources draw collection reads and one entity for
/// each way a mesh meets a crossfade, all in front of a camera at the origin.
fn lod_world() -> Option<LodScene> {
    let gpu = acacia_gpu_test_support::linked_gpu()?;
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<RenderLayers>("RenderLayers");

    let buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();
    let mut textures = TextureStore::new();
    let uploads = FrameUploadBatch::new();
    let defaults = DefaultMaterialBindGroups {
        empty: acacia_gpu::GpuBindGroupId::PLACEHOLDER,
        camera_layout: acacia_gpu::GpuBindGroupLayoutId::PLACEHOLDER,
        media_camera_layout: acacia_gpu::GpuBindGroupLayoutId::PLACEHOLDER,
        empty_layout: acacia_gpu::GpuBindGroupLayoutId::PLACEHOLDER,
        unlit: GpuBindGroupId::PLACEHOLDER,
        lit: GpuBindGroupId::PLACEHOLDER,
        pbr: GpuBindGroupId::PLACEHOLDER,
        stylized: GpuBindGroupId::PLACEHOLDER,
        unlit_layout: UnlitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        lit_layout: LitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        pbr_layout: PbrMaterial::bind_group_layout(&gpu, &mut bind_groups),
        stylized_layout: StylizedMaterial::bind_group_layout(&gpu, &mut bind_groups),
        model_layout: create_instance_table_layout(&gpu, &mut bind_groups),
        white_texture: crate::create_white_fallback_texture(&gpu, &mut textures),
        material_sampler: acacia_gpu::GpuSamplerId::PLACEHOLDER,
    };
    let lit = MaterialId(AssetId::new());
    let unlit = MaterialId(AssetId::new());
    let mut materials = MaterialStore::new();
    materials.insert(lit, LitMaterial::default());
    materials.insert(unlit, UnlitMaterial::default());

    let at = acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 5.0), glam::Quat::IDENTITY, glam::Vec3::ONE);
    let mut spawn = |material: MaterialId, level: u8, crossfade: f32, lod_meshes: Vec<acacia_loader::Handle<_>>| {
        let entity = world.spawn();
        world.add_component(entity, at);
        world.add_component(
            entity,
            acacia_render3d::engine::mesh_filter_with_lod_meshes(
                acacia_render3d::engine::mesh_filter_from_handle(loaded_mesh_handle(3)),
                lod_meshes,
            ),
        );
        world.add_component(entity, MeshRenderer::default().with_material(material));
        world.add_component(entity, LodIndex(level));
        world.add_component(entity, LodCrossfade(crossfade));
        entity
    };
    let levels = || vec![loaded_mesh_handle(30), loaded_mesh_handle(60)];
    let crossfading = spawn(lit, 0, CROSSFADE, levels());
    let fading_out = spawn(lit, 1, CROSSFADE, levels());
    let settled = spawn(lit, 0, 0.0, levels());
    let unlit_entity = spawn(unlit, 0, CROSSFADE, levels());
    let deformed = spawn(lit, 1, CROSSFADE, levels());
    let coarsest = spawn(lit, 2, CROSSFADE, levels());
    let pending = acacia_loader::Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&pending);
    let loading = spawn(lit, 1, CROSSFADE, vec![loaded_mesh_handle(30), pending]);

    let camera = world.spawn();
    world.add_component(camera, make_camera());
    world.add_component(camera, WorldTransform3D::identity());
    let static_owner = world.spawn();
    world.add_component(static_owner, at);
    let mut batches = StaticInstanceBatches::new();
    batches.insert(
        StaticInstanceOwner {
            entity: static_owner,
            key: 0,
        },
        vec![InstanceData::zeroed(); 3],
        vec![StaticInstanceBatch {
            mesh: loaded_mesh_handle(9),
            runtime_mesh: None,
            material: lit,
            range: InstanceRange { first: 1, count: 2 },
            bounds: Aabb3D::new(Vec3::new(-0.5, -0.5, 4.5), Vec3::new(0.5, 0.5, 5.5)),
            shadow_casting_mode: acacia_core::ShadowCastingMode::On,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );
    install_instance_table(&mut world);
    let mut table = world.remove_resource::<InstanceTable>().unwrap();
    batches.upload(&mut table, |_| 1);
    world.insert_resource(table);
    sync_instance_table(&mut world);

    let mut visibility = VisibilityBitset3D::new();
    for entity in [
        crossfading,
        fading_out,
        settled,
        unlit_entity,
        deformed,
        coarsest,
        loading,
    ] {
        visibility.set(entity.index(), true);
    }
    let mut overrides = MeshVertexOverrideStore::new();
    overrides.insert(deformed, GpuBufferId::PLACEHOLDER);

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(uploads);
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(SamplerCache::new());
    world.insert_resource(MeshGpuStore::new());
    world.insert_resource(MaterialBindGroupStore::new());
    world.insert_resource(defaults);
    world.insert_resource(materials);
    world.insert_resource(AuthoredMaterialGpuStore::new());
    world.insert_resource(AuthoredMaterialStore::new());
    world.insert_resource(visibility);
    world.insert_resource(overrides);
    world.insert_resource(batches);
    world.insert_resource(DrawLists::new());
    world.insert_resource(crate::shadow_feature::ShadowCasters::default());
    Some(LodScene {
        world,
        crossfading,
        fading_out,
        settled,
        unlit: unlit_entity,
        deformed,
        coarsest,
        loading,
        static_owner,
    })
}

impl LodScene {
    /// The draws collection must leave: both levels of each crossfading
    /// entity with complementary factors, its current level and the next
    /// coarser one, and one level with nothing dithered for every other
    /// entity.
    fn expected_lit_draws(&self) -> Vec<(u32, u32, f32, bool)> {
        let mut draws = vec![
            (self.crossfading.index(), 3, CROSSFADE, true),
            (self.crossfading.index(), 30, -CROSSFADE, true),
            (self.fading_out.index(), 30, CROSSFADE, true),
            (self.fading_out.index(), 60, -CROSSFADE, true),
            (self.settled.index(), 3, 0.0, false),
            (self.deformed.index(), 3, 0.0, true),
            (self.coarsest.index(), 60, 0.0, true),
            (self.loading.index(), 30, 0.0, true),
            (self.static_owner.index(), 9, 0.0, false),
        ];
        draws.sort_by_key(|&(entity, index_count, ..)| (entity, index_count));
        draws
    }
}

#[test]
fn frame_collection_draws_both_levels_of_a_crossfading_mesh() {
    let Some(mut scene) = lod_world() else {
        return;
    };
    let mut system = collect_draw_lists.into_system();
    system.initialize(&mut scene.world);
    system.run(&mut scene.world);

    let draw_lists = scene.world.resource::<DrawLists>();
    assert_eq!(lod_draws(&draw_lists.lit), scene.expected_lit_draws());
    assert_eq!(lod_draws(&draw_lists.unlit), [(scene.unlit.index(), 3, 0.0, true)]);
    let table = scene.world.resource::<InstanceTable>();
    for draw in draw_lists.lit.iter().chain(&draw_lists.unlit) {
        if draw.instances.is_some() {
            assert_eq!(draw.instance_range(), 1..3, "a static draw reads its batch");
            continue;
        }
        let row = table.record(draw.instance_range().start);
        assert_eq!(
            (row.entity_index, row.crossfade_factor),
            (draw.entity_index, draw.lod_fade)
        );
    }
}

#[test]
fn camera_collection_draws_both_levels_of_a_crossfading_mesh() {
    let Some(mut scene) = lod_world() else {
        return;
    };
    let camera = make_camera();
    let camera_entity = Entity::new(99, 1);
    let job = CameraRenderJob {
        entity: camera_entity,
        settings: camera_settings(&scene.world, camera_entity, &camera),
        camera,
        transform: WorldTransform3D::identity(),
        zone_query: None,
        zone_anchor: None,
        is_main: true,
    };
    assert!(collect_draw_lists_for_camera(&mut scene.world, &job));
    let draw_lists = scene.world.resource::<DrawLists>();
    assert_eq!(lod_draws(&draw_lists.lit), scene.expected_lit_draws());
    assert_eq!(lod_draws(&draw_lists.unlit), [(scene.unlit.index(), 3, 0.0, true)]);
    drop(draw_lists);

    let materials = scene.world.remove_resource::<MaterialBindGroupStore>().unwrap();
    assert!(!collect_draw_lists_for_camera(&mut scene.world, &job));
    scene.world.insert_resource(materials);

    let defaults = scene.world.remove_resource::<DefaultMaterialBindGroups>().unwrap();
    assert!(!collect_draw_lists_for_camera(&mut scene.world, &job));
    scene.world.insert_resource(defaults);

    let buffers = scene.world.remove_resource::<BufferStore>().unwrap();
    assert!(!collect_draw_lists_for_camera(&mut scene.world, &job));
    scene.world.insert_resource(buffers);

    let table = scene.world.remove_resource::<InstanceTable>().unwrap();
    assert!(!collect_draw_lists_for_camera(&mut scene.world, &job));
    scene.world.insert_resource(table);

    scene.world.remove_resource::<MeshGpuStore>();
    assert!(!collect_draw_lists_for_camera(&mut scene.world, &job));
}
