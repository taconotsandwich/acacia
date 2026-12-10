use super::*;
mod fixtures;
use acacia_ecs::World;
use acacia_render::camera::{CameraViewport, CameraViewportPixels};
use acacia_render::graph::RenderGraph;
use acacia_render::pipeline::RenderPipeline;
use acacia_render3d::Projection;
use acacia_render3d::visibility::VisibilityBitset3D;
use fixtures::loaded_mesh_handle;
use glam::{Quat, Vec2, Vec3};

mod lod_crossfade;
mod skinned_bounds;

fn make_camera() -> Camera3D {
    Camera3D {
        projection: Projection::Perspective {
            fov_y: std::f32::consts::FRAC_PI_2,
            aspect: 1.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    }
}

#[test]
fn authored_draw_preparation_keeps_ordered_passes_in_each_render_phase() {
    let opaque: Arc<[acacia_gpu::GpuRenderPipelineId]> = Arc::from([
        acacia_gpu::GpuRenderPipelineId::PLACEHOLDER,
        acacia_gpu::GpuRenderPipelineId::PLACEHOLDER,
    ]);
    let transparent: Arc<[acacia_gpu::GpuRenderPipelineId]> = Arc::from([acacia_gpu::GpuRenderPipelineId::PLACEHOLDER]);
    let prepared = PreparedAuthoredDraw {
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        pipelines: AuthoredMaterialPipelines {
            opaque: opaque.clone(),
            transparent: transparent.clone(),
        },
    };
    let mut draw_lists = DrawLists::new();

    push_authored_draws(
        &mut draw_lists,
        prepared,
        AuthoredDrawSource {
            entity_index: 17,
            material_id: MaterialId(acacia_core::AssetId::NIL),
            gpu_mesh: GpuMesh {
                vertex_buffer: acacia_gpu::GpuBufferId::PLACEHOLDER,
                index_buffer: acacia_gpu::GpuBufferId::PLACEHOLDER,
                vertex_count: 3,
                index_count: 3,
                vertex_format: acacia_mesh::MeshVertexAttributes::Position,
                has_lightmap_uvs: false,
            },
            vertex_buffer_override: None,
            model_matrix: Mat4::IDENTITY,
            bounds_center: Vec3::ZERO,
            bounds_radius: 1.0,
            slot: 0,
            sort_layer: 2,
            sort_order: 3,
            camera_distance: 4.0,
            crossfade: false,
        },
    );

    assert_eq!(draw_lists.authored_opaque.len(), 1);
    assert_eq!(draw_lists.authored_transparent.len(), 1);
    assert!(Arc::ptr_eq(&draw_lists.authored_opaque[0].pipelines, &opaque));
    assert!(Arc::ptr_eq(&draw_lists.authored_transparent[0].pipelines, &transparent));
    assert_eq!(
        draw_lists.authored_transparent[0].sort_key,
        SortKey::encode_transparent(2, 3, 4.0, 17)
    );
}

#[test]
fn collect_draw_lists_clears_each_frame() {
    let mut draw_lists = DrawLists::new();
    draw_lists.clear();
    assert!(draw_lists.unlit.is_empty());
    assert!(draw_lists.lit.is_empty());
    assert!(draw_lists.gbuffer.is_empty());
}

#[test]
fn render3d_pipeline_system_noop_without_gpu() {
    let mut world = World::new();
    world.insert_resource(RenderGraph::new(64, 64));
    world.insert_resource(RenderPipeline::new());

    render3d_pipeline_system(&mut world);

    let graph = world.resource::<RenderGraph>();
    assert_eq!(graph.pass_count(), 0);
}

#[test]
fn active_camera_viewport_uses_highest_priority_camera() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let low = world.spawn();
    world.add_component(
        low,
        Camera3D {
            priority: 1,
            viewport: CameraViewport {
                x: 0.0,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            },
            ..make_camera()
        },
    );
    world.add_component(low, GlobalTransform3D::identity());

    let high = world.spawn();
    world.add_component(
        high,
        Camera3D {
            priority: 10,
            viewport: CameraViewport {
                x: 0.5,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            },
            ..make_camera()
        },
    );
    world.add_component(high, GlobalTransform3D::identity());

    let output = active_camera_settings(&world);
    assert_eq!(
        output.viewport.pixel_rect(1920, 1080),
        CameraViewportPixels {
            x: 960,
            y: 0,
            width: 960,
            height: 1080,
        }
    );
}

#[test]
fn active_camera_output_carries_render_texture_handle() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            target_texture: 42,
            ..make_camera()
        },
    );
    world.add_component(camera, GlobalTransform3D::identity());

    let output = active_camera_settings(&world);
    assert_eq!(output.target_texture, Some(42));
}

#[test]
fn camera_render_jobs_are_sorted_by_priority() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    for priority in [5, -1, 10] {
        let entity = world.spawn();
        world.add_component(
            entity,
            Camera3D {
                priority,
                ..make_camera()
            },
        );
        world.add_component(entity, GlobalTransform3D::identity());
    }

    let priorities = camera_render_jobs(&world)
        .into_iter()
        .map(|job| job.camera.priority)
        .collect::<Vec<_>>();
    assert_eq!(priorities, vec![-1, 5, 10]);
}

#[test]
fn camera_render_jobs_render_overlay_stack_after_base() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let base = world.spawn();
    world.add_component(
        base,
        Camera3D {
            priority: 5,
            ..make_camera()
        },
    );
    world.add_component(base, GlobalTransform3D::identity());

    let overlay = world.spawn();
    world.add_component(
        overlay,
        Camera3D {
            priority: 100,
            render_type: CameraRenderType::Overlay,
            clear_mode: CameraClearMode::SolidColor,
            ..make_camera()
        },
    );
    world.add_component(overlay, GlobalTransform3D::identity());

    let mut stack = CameraOverlayStack::default();
    stack.add_overlay(base, overlay);
    world.insert_resource(stack);

    let jobs = camera_render_jobs(&world);

    assert_eq!(
        jobs.iter().map(|job| job.entity).collect::<Vec<_>>(),
        vec![base, overlay]
    );
    assert!(jobs[0].is_main);
    assert!(!jobs[1].is_main);
    assert_eq!(jobs[1].settings.color_clear, None);
    assert!(jobs[1].settings.clear_depth);
    assert!(!jobs[1].settings.draws_sky);
}

#[test]
fn camera_render_jobs_skip_unstacked_overlay_camera() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let overlay = world.spawn();
    world.add_component(
        overlay,
        Camera3D {
            priority: 100,
            render_type: CameraRenderType::Overlay,
            ..make_camera()
        },
    );
    world.add_component(overlay, GlobalTransform3D::identity());
    world.insert_resource(CameraOverlayStack::default());

    assert!(camera_render_jobs(&world).is_empty());
}

#[test]
fn active_camera_output_uses_solid_clear_color() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [0.2, 0.3, 0.4, 1.0],
            ..make_camera()
        },
    );
    world.add_component(camera, GlobalTransform3D::identity());

    let output = active_camera_settings(&world);
    assert_eq!(
        output.color_clear,
        Some(acacia_rhi::Color {
            r: 0.2f32 as f64,
            g: 0.3f32 as f64,
            b: 0.4f32 as f64,
            a: 1.0f32 as f64,
        })
    );
    assert!(output.clear_depth);
    assert!(!output.draws_sky);
}

#[test]
fn active_camera_output_draws_sky_only_for_skybox_clear() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let camera = world.spawn();
    world.add_component(camera, make_camera());
    world.add_component(camera, GlobalTransform3D::identity());

    let output = active_camera_settings(&world);
    assert!(output.draws_sky);

    world.add_component(
        camera,
        Camera3D {
            clear_mode: CameraClearMode::SolidColor,
            ..make_camera()
        },
    );

    let output = active_camera_settings(&world);
    assert!(!output.draws_sky);
}

#[test]
fn active_camera_output_honors_depth_only_and_dont_clear() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let depth_only = world.spawn();
    world.add_component(
        depth_only,
        Camera3D {
            priority: 1,
            clear_mode: CameraClearMode::DepthOnly,
            ..make_camera()
        },
    );
    world.add_component(depth_only, GlobalTransform3D::identity());

    let output = active_camera_settings(&world);
    assert_eq!(output.color_clear, None);
    assert!(output.clear_depth);

    let dont_clear = world.spawn();
    world.add_component(
        dont_clear,
        Camera3D {
            priority: 2,
            clear_mode: CameraClearMode::DontClear,
            ..make_camera()
        },
    );
    world.add_component(dont_clear, GlobalTransform3D::identity());

    let output = active_camera_settings(&world);
    assert_eq!(output.color_clear, None);
    assert!(!output.clear_depth);
    assert!(!output.draws_sky);
}

#[test]
fn camera_output_viewport_uses_physical_target_size() {
    let settings = ActiveCameraSettings {
        viewport: CameraViewport::FULL,
        clear_mode: CameraClearMode::SolidColor,
        color_clear: Some(acacia_rhi::Color::BLACK),
        clear_depth: true,
        draws_sky: false,
        environment_effects: acacia_render::camera::EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        target_texture: None,
        renderer: None,
        culling_mask: u32::MAX,
    };

    let output = settings.render_output(None, true, None);
    assert_eq!(
        output.viewport.pixel_rect(1920, 1080),
        CameraViewportPixels {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }
    );
}

#[test]
fn partial_camera_viewport_does_not_cover_whole_target() {
    let viewport = CameraViewport {
        x: 0.25,
        y: 0.0,
        width: 0.5,
        height: 1.0,
    }
    .pixel_rect(1920, 1080);

    assert!(!acacia_render::driver::viewport_covers_target(viewport, 1920, 1080));
    assert!(acacia_render::driver::viewport_covers_target(
        CameraViewport::FULL.pixel_rect(1920, 1080),
        1920,
        1080
    ));
}

#[test]
fn camera_uniforms_computation() {
    let camera = make_camera();
    let transform = GlobalTransform3D {
        position: Vec3::new(0.0, 5.0, 10.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    let pre_exposure = camera.exposure.exposure_multiplier_at(camera.exposure.ev100);
    let view = acacia_render3d::current_render_view_from_camera3d(Entity::new(1, 0), &camera, &transform);
    let uniforms = camera_uniforms(&camera, &transform, pre_exposure, &view, 0);

    assert_eq!(uniforms.camera_position, [0.0, 5.0, 10.0]);
    assert_eq!(uniforms.near, 0.1);
    assert_eq!(uniforms.far, 100.0);
    assert_eq!(uniforms.pre_exposure, pre_exposure);

    let roundtrip =
        glam::Mat4::from_cols_array_2d(&uniforms.view_proj) * glam::Mat4::from_cols_array_2d(&uniforms.inv_view_proj);
    for i in 0..4 {
        for j in 0..4 {
            let expected = if i == j { 1.0 } else { 0.0 };
            assert!(
                (roundtrip.col(i)[j] - expected).abs() < 1e-4,
                "view_proj * inv_view_proj should be identity at [{i}][{j}]: got {}",
                roundtrip.col(i)[j]
            );
        }
    }
}

#[test]
fn camera_uniforms_draw_through_the_jittered_view_and_keep_the_previous_frame() {
    let camera = make_camera();
    let transform = GlobalTransform3D {
        position: Vec3::new(0.0, 5.0, 10.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    let unjittered = camera.projection_matrix() * camera.view_matrix(&transform);
    let previous = Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0)) * unjittered;
    let jitter = Vec2::new(0.01, -0.02);
    let view = CurrentRenderView {
        view_projection: Mat4::from_translation(jitter.extend(0.0)) * unjittered,
        previous_view_projection: previous,
        jitter,
        previous_jitter: Vec2::new(-0.03, 0.04),
        ..acacia_render3d::current_render_view_from_camera3d(Entity::new(1, 0), &camera, &transform)
    };

    let uniforms = camera_uniforms(&camera, &transform, 1.0, &view, 5);

    let near = |actual: &[[f32; 4]; 4], expected: Mat4| Mat4::from_cols_array_2d(actual).abs_diff_eq(expected, 1e-5);
    assert!(near(&uniforms.view_proj, view.view_projection));
    assert!(near(
        &uniforms.proj,
        Mat4::from_translation(jitter.extend(0.0)) * camera.projection_matrix()
    ));
    assert!(near(&uniforms.inv_view_proj, view.view_projection.inverse()));
    assert!(near(&uniforms.unjittered_view_proj, unjittered));
    assert!(near(&uniforms.prev_view_proj, previous));
    assert_eq!(uniforms.jitter, [0.01, -0.02]);
    assert_eq!(uniforms.prev_jitter, [-0.03, 0.04]);
    assert_eq!(uniforms.frame_index, 5);
}

#[test]
fn visibility_filter_skips_invisible_entities() {
    let mut vis = VisibilityBitset3D::new();
    vis.set(0, true);
    vis.set(1, false);
    vis.set(2, true);

    assert!(vis.test(0));
    assert!(!vis.test(1));
    assert!(vis.test(2));
}

/// A loaded mesh handle whose `index_count` equals `index_count`, so the
/// resolved `GpuMesh` is identifiable by its index count.
#[cfg(test)]
/// The draw-build mesh resolution must return the GPU mesh for the selected
/// LOD level (distinct `index_count`), fall back to the primary mesh at
/// LOD 0 / when `lod_meshes` is empty, and fall back to the primary mesh
/// when the selected LOD asset is not yet loaded. Runs on a real adapter so
/// the upload path (and resulting `index_count`) is exercised end to end.
#[test]
fn resolve_lod_gpu_mesh_swaps_to_selected_lod_with_fallbacks() {
    use acacia_core::AssetId;
    use acacia_gpu::BufferStore;
    use acacia_loader::Handle;
    use acacia_mesh::Mesh;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = BufferStore::new();
    let mut store = MeshGpuStore::new();

    let multi_lod = MeshFilter3D {
        mesh: loaded_mesh_handle(3),
        lod_meshes: vec![loaded_mesh_handle(30), loaded_mesh_handle(60), loaded_mesh_handle(90)],
    };

    // Forced LOD index picks the matching LOD mesh's index_count.
    let lod1 = resolve_lod_gpu_mesh(&multi_lod, 1, &mut store, &gpu, &mut buffers).expect("LOD 1 mesh resolves");
    assert_eq!(lod1.index_count, 60, "LOD 1 mesh selected by index");
    let lod2 = resolve_lod_gpu_mesh(&multi_lod, 2, &mut store, &gpu, &mut buffers).expect("LOD 2 mesh resolves");
    assert_eq!(lod2.index_count, 90, "LOD 2 mesh selected by index");

    // LOD 0 maps to the first LOD slot (highest detail), not the primary.
    let lod0 = resolve_lod_gpu_mesh(&multi_lod, 0, &mut store, &gpu, &mut buffers).expect("LOD 0 mesh resolves");
    assert_eq!(lod0.index_count, 30, "LOD 0 maps to lod_meshes[0]");

    // Out-of-range index falls back to the primary mesh.
    let oob = resolve_lod_gpu_mesh(&multi_lod, 7, &mut store, &gpu, &mut buffers)
        .expect("out-of-range LOD falls back to primary");
    assert_eq!(oob.index_count, 3, "out-of-range index uses primary mesh");

    // Common case: no LOD meshes authored -> primary mesh at any level.
    let no_lod = MeshFilter3D {
        mesh: loaded_mesh_handle(12),
        lod_meshes: Vec::new(),
    };
    let primary =
        resolve_lod_gpu_mesh(&no_lod, 3, &mut store, &gpu, &mut buffers).expect("no-LOD entity resolves primary mesh");
    assert_eq!(primary.index_count, 12, "empty lod_meshes uses primary mesh");

    // Selected LOD asset not yet loaded -> primary mesh fallback (no pop).
    let loading: Handle<Mesh> = Handle::new(AssetId::new());
    loading.set_loading();
    let pending_lod = MeshFilter3D {
        mesh: loaded_mesh_handle(7),
        lod_meshes: vec![loading],
    };
    let fallback = resolve_lod_gpu_mesh(&pending_lod, 0, &mut store, &gpu, &mut buffers)
        .expect("unloaded LOD mesh falls back to primary");
    assert_eq!(
        fallback.index_count, 7,
        "not-yet-loaded LOD mesh must fall back to the primary mesh"
    );
}

#[test]
fn camera_collection_skips_disabled_renderers() {
    use super::camera_collection::{BillboardRows, MeshRows, SkinnedMeshRows, active_entities};

    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    let mut spawn_mesh = |skinned: bool| {
        let entity = world.spawn();
        world.add_component(entity, GlobalTransform3D::identity());
        world.add_component(
            entity,
            MeshFilter3D {
                mesh: loaded_mesh_handle(3),
                lod_meshes: Vec::new(),
            },
        );
        world.add_component(entity, MeshRenderer3D::default());
        if skinned {
            world.add_component(entity, SkinnedMeshRenderer3D::default());
        }
        entity
    };
    let mesh = spawn_mesh(false);
    let disabled_mesh = spawn_mesh(false);
    let skinned = spawn_mesh(true);
    let disabled_skin = spawn_mesh(true);
    let billboard = world.spawn();
    let disabled_billboard = world.spawn();
    for entity in [billboard, disabled_billboard] {
        world.add_component(entity, GlobalTransform3D::identity());
        world.add_component(entity, BillboardRenderer::default());
    }
    world.set_component_enabled::<MeshRenderer3D>(disabled_mesh, false);
    world.set_component_enabled::<SkinnedMeshRenderer3D>(disabled_skin, false);
    world.set_component_enabled::<BillboardRenderer>(disabled_billboard, false);

    // A disabled skin leaves the mesh to draw unskinned.
    assert_eq!(active_entities::<MeshRows>(&world), vec![mesh, disabled_skin]);
    assert_eq!(active_entities::<SkinnedMeshRows>(&world), vec![skinned]);
    assert_eq!(active_entities::<BillboardRows>(&world), vec![billboard]);
}

#[test]
fn prepare_instance_table_billboard_collection_and_finalize_draws_work_on_gpu() {
    use acacia_core::AssetId;
    use acacia_ecs::{IntoSystem, System};
    use acacia_gpu::{BindGroupStore, BufferStore, FrameUploadBatch, SamplerCache, Tex2DRegistry, TextureStore};
    use acacia_render3d::{create_instance_table_layout, install_instance_table, sync_instance_table};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<RenderLayers>("RenderLayers");

    let mut bind_groups = BindGroupStore::new();
    let mut textures = TextureStore::new();
    let defaults = DefaultMaterialBindGroups {
        unlit: GpuBindGroupId::PLACEHOLDER,
        lit: GpuBindGroupId::PLACEHOLDER,
        pbr: GpuBindGroupId::PLACEHOLDER,
        stylized: GpuBindGroupId::PLACEHOLDER,
        unlit_layout: crate::UnlitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        lit_layout: crate::LitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        pbr_layout: crate::PbrMaterial::bind_group_layout(&gpu, &mut bind_groups),
        stylized_layout: crate::StylizedMaterial::bind_group_layout(&gpu, &mut bind_groups),
        model_layout: create_instance_table_layout(&gpu, &mut bind_groups),
        white_texture: crate::create_white_fallback_texture(&gpu, &mut textures),
        material_sampler: acacia_gpu::GpuSamplerId::PLACEHOLDER,
    };

    let mat_id = MaterialId(AssetId::new());
    let mut materials = MaterialStore::new();
    materials.insert(mat_id, crate::UnlitMaterial::default());

    let camera = world.spawn();
    world.add_component(camera, make_camera());
    world.add_component(camera, GlobalTransform3D::identity());

    let billboard = world.spawn();
    world.add_component(
        billboard,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 4.0),
            ..GlobalTransform3D::identity()
        },
    );
    world.add_component(
        billboard,
        BillboardRenderer {
            material: mat_id,
            size: Vec2::new(1.0, 1.0),
            ..Default::default()
        },
    );

    let mut visibility = VisibilityBitset3D::new();
    visibility.set(billboard.index(), true);

    install_instance_table(&mut world);
    sync_instance_table(&mut world);

    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(FrameUploadBatch::new());
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(Tex2DRegistry::new());
    world.insert_resource(SamplerCache::new());
    world.insert_resource(MeshGpuStore::new());
    world.insert_resource(MaterialBindGroupStore::new());
    world.insert_resource(defaults);
    world.insert_resource(materials);
    world.insert_resource(AuthoredMaterialGpuStore::new());
    world.insert_resource(AuthoredMaterialStore::new());
    world.insert_resource(visibility);
    world.insert_resource(DrawLists::new());
    world.insert_resource(crate::shadow_feature::ShadowCasters::default());
    world.insert_resource(BillboardQuadGpuMesh::new());
    world.insert_resource(IndirectDrawBuffer::new());
    world.insert_resource(acacia_render3d::StaticInstanceBatches::new());

    assert!(world.resource::<InstanceTable>().buffer().is_none());
    let mut init_sys = prepare_instance_table.into_system();
    init_sys.initialize(&mut world);
    init_sys.run(&mut world);
    assert!(world.resource::<InstanceTable>().buffer().is_some());
    assert!(world.resource::<InstanceTable>().bind_group().is_some());

    let cam_data = make_camera();
    let job = CameraRenderJob {
        entity: camera,
        settings: camera_settings(&world, camera, &cam_data),
        camera: cam_data,
        transform: GlobalTransform3D::identity(),
        zone_query: None,
        zone_anchor: None,
        is_main: true,
    };
    assert!(camera_collection::collect_draw_lists_for_camera(&mut world, &job));
    let (cmd_crossfade, cmd_moving, cmd_radius, cmd_matrix) = {
        let lists = world.resource::<DrawLists>();
        let cmd = lists
            .unlit
            .iter()
            .find(|cmd| cmd.entity_index == billboard.index())
            .expect("billboard command collected");
        (cmd.crossfade, cmd.moving, cmd.bounds_radius, cmd.model_matrix)
    };
    assert!(!cmd_crossfade);
    assert!(!cmd_moving);

    let slot = world
        .resource::<InstanceTable>()
        .slot_of(billboard)
        .expect("billboard slot");
    let record = *world.resource::<InstanceTable>().record(slot);
    assert_eq!(record.flags, acacia_render3d::INSTANCE_FLAG_BILLBOARD);
    assert_eq!(cmd_radius, record.bounds_radius);
    assert_eq!(cmd_matrix, Mat4::from_cols_array_2d(&record.model_matrix));

    // Initial upload flushes the table; subsequent camera orbits queue zero billboard writes.
    camera_preparation::finalize_camera_draws(&mut world);
    assert_eq!(world.resource::<InstanceTable>().pending_upload_count(), 0);

    let orbited_job = CameraRenderJob {
        transform: GlobalTransform3D {
            position: Vec3::new(1.5, -0.5, -1.0),
            rotation: Quat::from_rotation_y(-0.25),
            scale: Vec3::ONE,
        },
        ..job.clone()
    };
    assert!(camera_collection::collect_draw_lists_for_camera(
        &mut world,
        &orbited_job
    ));
    assert_eq!(
        world.resource::<InstanceTable>().pending_upload_count(),
        0,
        "camera motion must not rewrite billboard records in the instance table"
    );

    world.resource_mut::<InstanceTable>().set_gi(slot, 3);
    assert!(world.resource::<InstanceTable>().pending_upload_count() > 0);
    camera_preparation::finalize_camera_draws(&mut world);
    assert_eq!(world.resource::<InstanceTable>().pending_upload_count(), 0);

    assert!(!collection::skinned_moving(false, false));
    assert!(collection::skinned_moving(true, false));
    assert!(collection::skinned_moving(false, true));
}

#[test]
fn collect_skinned_entity_builds_draw_command_and_override() {
    use acacia_core::AssetId;
    use acacia_ecs::{IntoSystem, System};
    use acacia_gpu::{BindGroupStore, BufferStore, FrameUploadBatch, SamplerCache, Tex2DRegistry, TextureStore};
    use acacia_render3d::{create_instance_table_layout, install_instance_table, sync_instance_table};

    let Some(gpu) = acacia_gpu_test_support::gpu_or_skip(acacia_gpu::GpuDevice::new_with_backend_factory(
        None,
        &acacia_gpu_test_support::gpu_test_graphics_config(),
        "skinned-collection-wgpu",
        std::sync::Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )) else {
        return;
    };
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<RenderLayers>("RenderLayers");

    let mut bind_groups = BindGroupStore::new();
    let mut textures = TextureStore::new();
    let defaults = DefaultMaterialBindGroups {
        unlit: GpuBindGroupId::PLACEHOLDER,
        lit: GpuBindGroupId::PLACEHOLDER,
        pbr: GpuBindGroupId::PLACEHOLDER,
        stylized: GpuBindGroupId::PLACEHOLDER,
        unlit_layout: crate::UnlitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        lit_layout: crate::LitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        pbr_layout: crate::PbrMaterial::bind_group_layout(&gpu, &mut bind_groups),
        stylized_layout: crate::StylizedMaterial::bind_group_layout(&gpu, &mut bind_groups),
        model_layout: create_instance_table_layout(&gpu, &mut bind_groups),
        white_texture: crate::create_white_fallback_texture(&gpu, &mut textures),
        material_sampler: acacia_gpu::GpuSamplerId::PLACEHOLDER,
    };

    let mat_id = MaterialId(AssetId::new());
    let mut materials = MaterialStore::new();
    materials.insert(mat_id, crate::UnlitMaterial::default());

    let camera = world.spawn();
    world.add_component(camera, make_camera());
    world.add_component(camera, GlobalTransform3D::identity());

    let skinned = world.spawn();
    world.add_component(skinned, GlobalTransform3D::identity());
    world.add_component(
        skinned,
        MeshFilter3D {
            mesh: loaded_mesh_handle(3),
            lod_meshes: Vec::new(),
        },
    );
    world.add_component(
        skinned,
        MeshRenderer3D {
            material: mat_id,
            ..Default::default()
        },
    );
    let mut skinned_renderer = SkinnedMeshRenderer3D::default();
    skinned_renderer.set_skinning(
        vec![Mat4::IDENTITY],
        vec![acacia_core::SkinInfluence::from_arrays([0; 4], [1.0, 0.0, 0.0, 0.0])],
    );
    world.add_component(skinned, skinned_renderer);

    let mut visibility = VisibilityBitset3D::new();
    visibility.set(skinned.index(), true);

    install_instance_table(&mut world);
    sync_instance_table(&mut world);

    let mut shaders = acacia_shader::ShaderLibrary::new();
    let interface_digest = [1u8; 32];
    let mut backend_abi = Vec::new();
    backend_abi.extend_from_slice(b"WGPA");
    backend_abi.extend_from_slice(&1u32.to_le_bytes());
    backend_abi.extend_from_slice(&30u16.to_le_bytes());
    backend_abi.extend_from_slice(&[0u8; 2]);
    backend_abi.extend_from_slice(&interface_digest);
    backend_abi.extend_from_slice(&1u32.to_le_bytes());
    backend_abi.extend_from_slice(&1u64.to_le_bytes());
    backend_abi.extend_from_slice(&1u64.to_le_bytes());
    backend_abi.push(4);
    backend_abi.extend_from_slice(&[0u8; 3]);
    backend_abi.extend_from_slice(&7u32.to_le_bytes());
    backend_abi.extend_from_slice(b"cs_main");
    backend_abi.extend_from_slice(&0u32.to_le_bytes());
    backend_abi.extend_from_slice(&0u32.to_le_bytes());
    backend_abi.push(0);
    backend_abi.extend_from_slice(&[0u8; 3]);
    let entry_id = acacia_rhi::ShaderEntryPointId::new(1, 1).unwrap();
    let package = acacia_gpu::api::ShaderArtifactPackage::new(
        vec![acacia_rhi::ShaderDescriptor {
            label: Some("test_skinned_deform".to_string()),
            package_digest: [1u8; 32],
            artifact_digest: [1u8; 32],
            interface_digest,
            artifact: acacia_rhi::ShaderArtifact {
                backend: acacia_rhi::BackendId::WGPU,
                format: acacia_rhi::ArtifactFormatId::WGPU_WGSL,
                payload: b"@compute @workgroup_size(1) fn cs_main() {}".as_slice().into(),
                backend_abi: backend_abi.into(),
            },
        }],
        vec![acacia_gpu::api::ShaderEntryPoint {
            stage: acacia_rhi::ShaderStage::Compute,
            name: "cs_main".to_string(),
            id: entry_id,
        }],
        Vec::new(),
    )
    .unwrap();
    for kernel in ["skinned_deform", "skinned_surface_frame"] {
        shaders
            .insert(
                acacia_shader::VariantKey::new(kernel, std::collections::BTreeSet::new()),
                package.clone(),
            )
            .unwrap();
    }
    let mut skinned_store = acacia_render3d::SkinnedMeshGpuStore::new();
    skinned_store.install_deformer(acacia_render3d::SkinnedMeshDeformerGpu::from_library(&gpu, &shaders).unwrap());

    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(FrameUploadBatch::new());
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(Tex2DRegistry::new());
    world.insert_resource(SamplerCache::new());
    world.insert_resource(MeshGpuStore::new());
    world.insert_resource(MaterialBindGroupStore::new());
    world.insert_resource(defaults);
    world.insert_resource(materials);
    world.insert_resource(AuthoredMaterialGpuStore::new());
    world.insert_resource(AuthoredMaterialStore::new());
    world.insert_resource(visibility);
    world.insert_resource(DrawLists::new());
    world.insert_resource(crate::shadow_feature::ShadowCasters::default());
    world.insert_resource(BillboardQuadGpuMesh::new());
    world.insert_resource(IndirectDrawBuffer::new());
    world.insert_resource(acacia_render3d::StaticInstanceBatches::new());
    world.insert_resource(skinned_store);

    let mut init_sys = prepare_instance_table.into_system();
    init_sys.initialize(&mut world);
    init_sys.run(&mut world);

    let cam_data = make_camera();
    let job = CameraRenderJob {
        entity: camera,
        settings: camera_settings(&world, camera, &cam_data),
        camera: cam_data,
        transform: GlobalTransform3D::identity(),
        zone_query: None,
        zone_anchor: None,
        is_main: true,
    };
    assert!(camera_collection::collect_draw_lists_for_camera(&mut world, &job));
    assert!(
        world
            .resource::<DrawLists>()
            .unlit
            .iter()
            .any(|cmd| cmd.entity_index == skinned.index() && cmd.vertex_buffer_override.is_some())
    );
}
