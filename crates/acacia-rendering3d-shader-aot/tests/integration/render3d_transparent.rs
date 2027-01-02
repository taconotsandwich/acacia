mod support;

use acacia_app::{FrameExecution, RenderLayerMask};
use acacia_core::Color;
use acacia_core::engine::EntityBits;
use acacia_ecs::WorldTransform3D;
use acacia_gpu::{GpuDevice, RuntimeRenderTextureRegistry, TextureFormat};
use acacia_material::DrawLists;
use acacia_mesh::primitives::{cube_mesh, sphere_mesh};
use acacia_render::camera::CameraClearMode;
use acacia_render3d::{Camera3D, CameraLens, InstanceTable, ProjectionType, supports_indirect_first_instance};
use glam::{Quat, Vec3};

use support::{
    FixtureItem, SIZE, TestScene, cpu_reference_order, decode_interleaved_or_multimesh_order, read_center_pixel,
    readback_transparent_graph, wide_ortho_camera,
};

fn check_single_group_uniform_and_multimesh_readback(gpu: &GpuDevice) {
    // 1. SingleGroupUniform: 1 material, 1 mesh, testing back-to-front compaction, distance tie, and culling.
    let mut uniform_scene = TestScene::new(gpu);
    *uniform_scene
        .app
        .world
        .get_component_mut::<Camera3D>(uniform_scene.camera)
        .unwrap() = wide_ortho_camera();
    *uniform_scene
        .app
        .world
        .get_component_mut::<WorldTransform3D>(uniform_scene.camera)
        .unwrap() = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 0.0, 80.0),
        Quat::from_rotation_y(std::f32::consts::PI),
        Vec3::ONE,
    );

    let cube_data = cube_mesh();
    let cube_indices = cube_data.index_count() as u32;
    let cube = acacia_shader_test_support::loaded(cube_data);
    let mat = uniform_scene.insert_blend_material(Color::new(0.4, 0.8, 1.0, 0.5));

    let uniform_specs = [
        (Vec3::new(0.0, 0.0, 4.0), 0u8, 0i16, 1u32),
        (Vec3::new(2.0, 0.0, 0.0), 0, 0, 1),
        (Vec3::new(-2.0, 0.0, 0.0), 0, 0, 1),
        (Vec3::new(0.0, 0.0, -4.0), 0, 0, 1),
        (Vec3::new(0.0, 0.0, 4.0), 1, 0, 1),
        (Vec3::new(0.0, 40.0, 0.0), 0, 0, 1),
        (Vec3::new(0.0, 0.0, 0.0), 0, 0, 4),
    ];
    let mut uniform_items = Vec::new();
    for (pos, sort_layer, sort_order, layer_mask) in uniform_specs {
        let entity =
            uniform_scene.spawn_mesh_with_material(cube.clone(), mat, pos, 1.0, (sort_layer, sort_order), layer_mask);
        uniform_items.push(FixtureItem {
            entity,
            pos,
            sort_layer,
            sort_order,
            layer_mask,
            expected_index_count: cube_indices,
        });
    }
    uniform_scene.app.run_frame(FrameExecution::UpdateAndRender);

    let narrow_cam = Camera3D::default()
        .with_projection_type(ProjectionType::Orthographic {
            left: -6.0,
            right: 6.0,
            bottom: -6.0,
            top: 6.0,
        })
        .with_lens(CameraLens {
            near_clip: 0.1,
            far_clip: 30.0,
            ..CameraLens::default()
        })
        .with_culling_mask(RenderLayerMask::new(1));
    let pos_z_tf = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 0.0, 12.0),
        Quat::from_rotation_y(std::f32::consts::PI),
        Vec3::ONE,
    );
    let expected_uniform: Vec<u32> = {
        let table = uniform_scene.app.world.resource::<InstanceTable>();
        cpu_reference_order(&uniform_items, &table, &narrow_cam, &pos_z_tf)
            .into_iter()
            .map(|(entity_idx, _)| entity_idx)
            .collect()
    };
    assert_eq!(expected_uniform.len(), 5);

    *uniform_scene
        .app
        .world
        .get_component_mut::<Camera3D>(uniform_scene.camera)
        .unwrap() = narrow_cam.clone();
    *uniform_scene
        .app
        .world
        .get_component_mut::<WorldTransform3D>(uniform_scene.camera)
        .unwrap() = pos_z_tf;
    let rb_uniform = readback_transparent_graph(gpu, &mut uniform_scene.app.world, 1, uniform_items.len());
    assert_eq!(rb_uniform.args[0].index_count, cube_indices);
    assert_eq!(rb_uniform.args[0].instance_count, 5);
    assert_eq!(rb_uniform.args[0].first_instance, 0);
    let got_uniform: Vec<u32> = rb_uniform.instances[..5].iter().map(|i| i.entity_index).collect();
    assert_eq!(got_uniform, expected_uniform);

    // 2. SingleGroupMultiMesh: 1 shared material across 2 pooled meshes (cube + sphere -> 1 MeshPool group).
    let mut mm_scene = TestScene::new(gpu);
    *mm_scene
        .app
        .world
        .get_component_mut::<Camera3D>(mm_scene.camera)
        .unwrap() = wide_ortho_camera();
    *mm_scene
        .app
        .world
        .get_component_mut::<WorldTransform3D>(mm_scene.camera)
        .unwrap() = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 0.0, 80.0),
        Quat::from_rotation_y(std::f32::consts::PI),
        Vec3::ONE,
    );
    let sphere_data = sphere_mesh(8, 8);
    let sphere_indices = sphere_data.index_count() as u32;
    let sphere = acacia_shader_test_support::loaded(sphere_data);
    let mm_mat = mm_scene.insert_blend_material(Color::new(0.9, 0.5, 0.2, 0.5));
    let mm_specs = [
        (cube.clone(), Vec3::new(0.0, 0.0, 3.0), cube_indices, 1u32),
        (sphere.clone(), Vec3::new(0.0, 0.0, -3.0), sphere_indices, 1),
        (cube, Vec3::new(0.0, 0.0, 0.0), cube_indices, 1),
        (sphere, Vec3::new(0.0, 45.0, 0.0), sphere_indices, 1),
    ];
    let mut mm_items = Vec::new();
    for (mesh, pos, expected_index_count, layer_mask) in mm_specs {
        let entity = mm_scene.spawn_mesh_with_material(mesh, mm_mat, pos, 1.0, (0, 0), layer_mask);
        mm_items.push(FixtureItem {
            entity,
            pos,
            sort_layer: 0,
            sort_order: 0,
            layer_mask,
            expected_index_count,
        });
    }
    mm_scene.app.run_frame(FrameExecution::UpdateAndRender);

    let first_inst = supports_indirect_first_instance(gpu);
    let min_align = gpu.limits().min_storage_buffer_offset_alignment;
    let stride = if first_inst {
        1
    } else {
        acacia_material::opaque_batches::builder::instance_slice_alignment(min_align) as usize
    };
    let expected_mm = {
        let table = mm_scene.app.world.resource::<InstanceTable>();
        cpu_reference_order(&mm_items, &table, &narrow_cam, &pos_z_tf)
    };
    *mm_scene
        .app
        .world
        .get_component_mut::<Camera3D>(mm_scene.camera)
        .unwrap() = narrow_cam;
    *mm_scene
        .app
        .world
        .get_component_mut::<WorldTransform3D>(mm_scene.camera)
        .unwrap() = pos_z_tf;
    let rb_mm = readback_transparent_graph(gpu, &mut mm_scene.app.world, mm_items.len(), mm_items.len() * stride);
    let decoded_mm = decode_interleaved_or_multimesh_order(&rb_mm, mm_items.len(), 1, first_inst, min_align);
    let got_mm: Vec<(u32, u32)> = decoded_mm.iter().map(|(pair, _)| *pair).collect();
    assert_eq!(got_mm, expected_mm);
}

fn check_multi_view_draw_order_readback(gpu: &GpuDevice) {
    let mut scene = TestScene::new(gpu);
    *scene.app.world.get_component_mut::<Camera3D>(scene.camera).unwrap() = wide_ortho_camera();
    *scene
        .app
        .world
        .get_component_mut::<WorldTransform3D>(scene.camera)
        .unwrap() = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 0.0, 80.0),
        Quat::from_rotation_y(std::f32::consts::PI),
        Vec3::ONE,
    );

    let cube_data = cube_mesh();
    let sphere_data = sphere_mesh(8, 8);
    let cube_indices = cube_data.index_count() as u32;
    let sphere_indices = sphere_data.index_count() as u32;
    assert_ne!(cube_indices, sphere_indices);
    let cube = acacia_shader_test_support::loaded(cube_data);
    let sphere = acacia_shader_test_support::loaded(sphere_data);

    let mat_a = scene.insert_blend_material(Color::new(1.0, 0.2, 0.2, 0.5));
    let mat_b = scene.insert_blend_material(Color::new(0.2, 1.0, 0.2, 0.5));

    // Mix cubes, spheres, and a transparent billboard across 3 groups (2 pooled materials + 1 standalone
    // billboard quad) with scrambled spawn order, exact same-position tie, symmetric off-axis ties,
    // sort_layer/sort_order overrides, layer masks, and an out-of-frustum outlier.
    let specs = [
        (
            Some(cube.clone()),
            mat_a,
            [0.0, 0.0, -3.0],
            (0u8, 0i16),
            1u32,
            cube_indices,
        ),
        (Some(sphere.clone()), mat_a, [2.0, 0.0, 0.0], (0, 0), 1, sphere_indices),
        (Some(cube.clone()), mat_b, [0.0, 0.0, 0.0], (0, 0), 1, cube_indices),
        (Some(sphere.clone()), mat_a, [0.0, 0.0, 0.0], (0, 0), 1, sphere_indices),
        (Some(cube.clone()), mat_b, [-2.0, 0.0, 0.0], (0, 0), 1, cube_indices),
        (None, mat_b, [0.0, 0.0, 1.5], (0, 0), 1, 6),
        (Some(sphere.clone()), mat_b, [0.0, 0.0, 3.0], (0, 0), 1, sphere_indices),
        (Some(cube.clone()), mat_a, [0.0, 0.0, 3.0], (0, 5), 2, cube_indices),
        (Some(sphere), mat_b, [0.0, 0.0, -3.0], (1, 0), 4, sphere_indices),
        (Some(cube), mat_a, [0.0, 40.0, 0.0], (0, 0), 1, cube_indices),
    ];

    let mut items = Vec::with_capacity(specs.len());
    for (mesh_opt, mat, pos_arr, sort, layer_mask, expected_index_count) in specs {
        let pos = Vec3::from_array(pos_arr);
        let entity = match mesh_opt {
            Some(mesh) => scene.spawn_mesh_with_material(mesh, mat, pos, 1.0, sort, layer_mask),
            None => scene.spawn_billboard(mat, pos, 1.5, sort, layer_mask),
        };
        items.push(FixtureItem {
            entity,
            pos,
            sort_layer: sort.0,
            sort_order: sort.1,
            layer_mask,
            expected_index_count,
        });
    }

    scene.app.run_frame(FrameExecution::UpdateAndRender);

    let first_inst = supports_indirect_first_instance(gpu);
    let min_align = gpu.limits().min_storage_buffer_offset_alignment;
    let group_count = 3usize;
    let candidate_count = items.len();
    let stride = if first_inst {
        1
    } else {
        acacia_material::opaque_batches::builder::instance_slice_alignment(min_align) as usize
    };

    let ortho_cam = |culling_mask: u32| {
        Camera3D::default()
            .with_projection_type(ProjectionType::Orthographic {
                left: -6.0,
                right: 6.0,
                bottom: -6.0,
                top: 6.0,
            })
            .with_lens(CameraLens {
                near_clip: 0.1,
                far_clip: 30.0,
                ..CameraLens::default()
            })
            .with_culling_mask(RenderLayerMask::new(culling_mask))
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color([0.0, 0.0, 0.0, 1.0])
    };

    let angled_tf = {
        let pos = Vec3::new(6.0, 5.0, 8.0);
        let forward = (-pos).normalize();
        let right = Vec3::Y.cross(forward).normalize();
        let up = forward.cross(right);
        acacia_ecs::engine::world_transform_3d(
            pos,
            Quat::from_mat3(&glam::Mat3::from_cols(right, up, forward)),
            Vec3::ONE,
        )
    };
    let views = [
        (
            "view_+Z",
            ortho_cam(0b011),
            acacia_ecs::engine::world_transform_3d(
                Vec3::new(0.0, 0.0, 12.0),
                Quat::from_rotation_y(std::f32::consts::PI),
                Vec3::ONE,
            ),
        ),
        (
            "view_-Z_opposing",
            ortho_cam(0b011),
            acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, -12.0), Quat::IDENTITY, Vec3::ONE),
        ),
        (
            "view_+X_side_mask_101",
            ortho_cam(0b101),
            acacia_ecs::engine::world_transform_3d(
                Vec3::new(12.0, 0.0, 0.0),
                Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2),
                Vec3::ONE,
            ),
        ),
        (
            "view_angled_perspective",
            Camera3D::default()
                .with_projection_type(ProjectionType::Perspective { aspect: 1.0 })
                .with_lens(CameraLens {
                    field_of_view: std::f32::consts::FRAC_PI_2,
                    near_clip: 0.1,
                    far_clip: 40.0,
                    ..CameraLens::default()
                })
                .with_culling_mask(RenderLayerMask::new(0b111)),
            angled_tf,
        ),
    ];

    let mut orders_by_view = Vec::new();
    for (label, cam, tf) in &views {
        let expected = {
            let table = scene.app.world.resource::<InstanceTable>();
            cpu_reference_order(&items, &table, cam, tf)
        };
        assert!(
            expected.len() >= 7,
            "{label}: fixture view should keep at least 7 surviving draws, got {}",
            expected.len()
        );

        *scene.app.world.get_component_mut::<Camera3D>(scene.camera).unwrap() = cam.clone();
        *scene
            .app
            .world
            .get_component_mut::<WorldTransform3D>(scene.camera)
            .unwrap() = *tf;

        let rb = readback_transparent_graph(
            gpu,
            &mut scene.app.world,
            candidate_count * group_count,
            candidate_count * stride,
        );
        let decoded = decode_interleaved_or_multimesh_order(&rb, candidate_count, group_count, first_inst, min_align);
        let got: Vec<(u32, u32)> = decoded.iter().map(|(pair, _)| *pair).collect();
        assert_eq!(
            got, expected,
            "{label}: GPU transparent draw order must match CPU reference"
        );

        assert!(
            decoded
                .iter()
                .any(|(_, (first_index, base_vertex))| *first_index > 0 || *base_vertex > 0),
            "{label}: pooled distinct meshes must emit non-zero MeshPool first_index/base_vertex spans"
        );
        orders_by_view.push(got);
    }

    assert_ne!(
        orders_by_view[0], orders_by_view[1],
        "opposing +Z and -Z views must produce distinct back-to-front draw orders"
    );
    assert_ne!(
        orders_by_view[0], orders_by_view[2],
        "+X side view with distinct layer mask must produce its own culled and sorted order"
    );
}

#[test]
fn transparent_gpu_draw_order_readback_matches_cpu_across_modes_views_ties_and_mesh_pool() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    check_single_group_uniform_and_multimesh_readback(&gpu);
    check_multi_view_draw_order_readback(&gpu);
}

#[test]
fn transparent_gpu_draw_order_readback_matches_cpu_without_indirect_first_instance() {
    let Some(gpu) = super::render3d_bindings::render3d::fixture::gpu_without_first_instance(false) else {
        return;
    };
    check_single_group_uniform_and_multimesh_readback(&gpu);
    check_multi_view_draw_order_readback(&gpu);
}

#[test]
fn transparent_multi_view_cameras_composite_opposing_orders_billboards_and_ties_in_one_frame() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    // Main camera at z = +10 looking -Z (priority 10) and extra camera at z = -10 looking +Z (priority 0).
    let mut scene = TestScene::new(&gpu);
    *scene.app.world.get_component_mut::<Camera3D>(scene.camera).unwrap() = Camera3D::default()
        .with_priority(10)
        .with_projection_type(ProjectionType::Orthographic {
            left: -3.0,
            right: 3.0,
            bottom: -3.0,
            top: 3.0,
        })
        .with_lens(CameraLens {
            near_clip: 0.1,
            far_clip: 30.0,
            ..CameraLens::default()
        })
        .with_clear_mode(CameraClearMode::SolidColor)
        .with_clear_color([0.0, 0.0, 0.0, 1.0])
        .with_culling_mask(RenderLayerMask::new(1));
    *scene
        .app
        .world
        .get_component_mut::<WorldTransform3D>(scene.camera)
        .unwrap() = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 0.0, 10.0),
        Quat::from_rotation_y(std::f32::consts::PI),
        Vec3::ONE,
    );

    let extra_rt = scene
        .app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(SIZE, SIZE, TextureFormat::Rgba8UnormSrgb)
        .expect("extra camera render texture");
    let extra_cam = scene.app.world.spawn();
    scene.app.world.add_component(
        extra_cam,
        Camera3D::default()
            .with_priority(0)
            .with_target_texture(acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RuntimeRenderTexture(extra_rt.value()),
            ))
            .unwrap()
            .with_projection_type(ProjectionType::Orthographic {
                left: -3.0,
                right: 3.0,
                bottom: -3.0,
                top: 3.0,
            })
            .with_lens(CameraLens {
                near_clip: 0.1,
                far_clip: 30.0,
                ..CameraLens::default()
            })
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color([0.0, 0.0, 0.0, 1.0])
            .with_culling_mask(RenderLayerMask::new(1)),
    );
    scene.app.world.add_component(
        extra_cam,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, -10.0), Quat::IDENTITY, Vec3::ONE),
    );

    // Red transparent billboard at z = -2, green transparent cube at z = +2,
    // plus out-of-frustum and wrong-layer blue cubes.
    let red_mat = scene.insert_blend_material(Color::new(1.0, 0.0, 0.0, 0.5));
    scene.spawn_billboard(red_mat, Vec3::new(0.0, 0.0, -2.0), 4.0, (0, 0), 1);
    scene.spawn_cube(Vec3::new(0.0, 0.0, 2.0), Color::new(0.0, 1.0, 0.0, 0.5), (0, 0), 1);
    scene.spawn_cube(Vec3::new(50.0, 0.0, 0.0), Color::new(0.0, 0.0, 1.0, 1.0), (2, 0), 1);
    scene.spawn_cube(Vec3::new(0.0, 0.0, 0.0), Color::new(0.0, 0.0, 1.0, 1.0), (2, 0), 4);

    let main_px = scene.render_center_pixel(&gpu);
    let extra_tex = scene
        .app
        .world
        .resource::<RuntimeRenderTextureRegistry>()
        .get(extra_rt)
        .and_then(|rt| acacia_gpu::engine::RuntimeRenderTextureState::of(rt).color_texture)
        .expect("extra camera color texture");
    let extra_px = read_center_pixel(&gpu, &scene.app.world, extra_tex);

    assert!(
        main_px[1] > main_px[0] + 20 && main_px[2] == 0,
        "main +Z view must composite near green cube over far red billboard with zero culled blue, got {main_px:?}"
    );
    assert!(
        extra_px[0] > extra_px[1] + 20 && extra_px[2] == 0,
        "extra -Z view must composite near red billboard over far green cube with zero culled blue, got {extra_px:?}"
    );

    // Equal distance tie + empty view checks.
    let mut tie_scene = TestScene::new(&gpu);
    let (e1, _) = tie_scene.spawn_cube(Vec3::new(0.0, 0.0, 6.0), Color::new(1.0, 0.0, 0.0, 0.5), (0, 0), 1);
    let (e2, _) = tie_scene.spawn_cube(Vec3::new(0.0, 0.0, 6.0), Color::new(0.0, 1.0, 0.0, 0.5), (0, 0), 1);
    assert!(e1.index() < e2.index());
    let tie_px = tie_scene.render_center_pixel(&gpu);
    assert!(
        tie_px[1] > tie_px[0] + 20,
        "higher entity_index green must draw after lower entity_index red on distance tie, got {tie_px:?}"
    );

    tie_scene
        .app
        .world
        .get_component_mut::<Camera3D>(tie_scene.camera)
        .unwrap()
        .set_culling_mask(RenderLayerMask::new(8));
    let empty_px = tie_scene.render_center_pixel(&gpu);
    assert_eq!(empty_px, [0, 0, 0, 255]);
    assert!(tie_scene.app.world.resource::<DrawLists>().transparent.is_empty());
}

#[test]
fn transparent_gpu_grouped_mode_sorts_layers_and_within_each_group() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    // 24 distinct materials * 22 instances = 528 > MAX_INTERLEAVED_SLOTS (512) -> Grouped mode.
    // Spawn group 0 on sort_layer=2 (green) FIRST and group 23 on sort_layer=0 (red) LAST so Grouped
    // mode must reorder sort_layer=0 ahead of sort_layer=2 (compositing green over red).
    let mut scene = TestScene::new(&gpu);
    let mut materials = Vec::new();
    for i in 0..24u32 {
        let color = if i == 0 {
            Color::new(0.0, 1.0, 0.0, 0.75)
        } else if i == 23 {
            Color::new(1.0, 0.0, 0.0, 0.5)
        } else {
            Color::new(0.0, 0.0, 0.0, 0.5)
        };
        materials.push(scene.insert_blend_material(color));
    }
    let mesh = acacia_shader_test_support::loaded(cube_mesh());
    let mut red_expected = Vec::new();
    for (g, &material) in materials.iter().enumerate() {
        let sort_layer = if g == 0 { 2 } else { 0 };
        for k in 0..22u32 {
            let pos = if g == 0 && k == 0 {
                Vec3::new(0.0, 0.0, 12.0)
            } else if g == 23 && k < 4 {
                Vec3::new(0.0, 0.0, 4.0 + (k as f32) * 2.0)
            } else {
                Vec3::new(8.0, 0.0, 5.0 + k as f32 * 0.1)
            };
            let entity = scene.spawn_mesh_with_material(mesh.clone(), material, pos, 2.0, (sort_layer, 0), 1);
            if g == 23 && k < 4 {
                red_expected.push((pos.z, entity.index()));
            }
        }
    }

    *scene.app.world.get_component_mut::<Camera3D>(scene.camera).unwrap() = Camera3D::default()
        .with_projection_type(ProjectionType::Orthographic {
            left: -15.0,
            right: 15.0,
            bottom: -15.0,
            top: 15.0,
        })
        .with_lens(CameraLens {
            near_clip: 0.1,
            far_clip: 50.0,
            ..CameraLens::default()
        })
        .with_clear_mode(CameraClearMode::SolidColor)
        .with_clear_color([0.0, 0.0, 0.0, 1.0])
        .with_culling_mask(RenderLayerMask::new(1));
    let px = scene.render_center_pixel(&gpu);
    assert!(
        px[1] > px[0] + 15,
        "grouped mode must composite sort_layer=2 green after sort_layer=0 red despite spawn order, got {px:?}"
    );

    // Narrow camera frustum to [-3, 3] on GPU so 523 offscreen candidates are GPU-culled,
    // red (sort_layer=0, group index 22 after layer sort) has 4 back-to-front instances,
    // and green (sort_layer=2, group index 23) has 1 instance.
    *scene.app.world.get_component_mut::<Camera3D>(scene.camera).unwrap() = Camera3D::default()
        .with_projection_type(ProjectionType::Orthographic {
            left: -3.0,
            right: 3.0,
            bottom: -3.0,
            top: 3.0,
        })
        .with_lens(CameraLens {
            near_clip: 0.1,
            far_clip: 30.0,
            ..CameraLens::default()
        })
        .with_culling_mask(RenderLayerMask::new(1));
    let rb = readback_transparent_graph(&gpu, &mut scene.app.world, 24, 528);
    assert_eq!(rb.args.iter().take(22).map(|a| a.instance_count).sum::<u32>(), 0);
    let red_group = rb.args[22];
    assert_eq!(red_group.instance_count, 4);
    let base = red_group.first_instance as usize;
    let got_entities: Vec<u32> = (0..4).map(|k| rb.instances[base + k].entity_index).collect();
    red_expected.sort_by(|a, b| b.0.total_cmp(&a.0));
    let expected_entities: Vec<u32> = red_expected.into_iter().map(|(_, idx)| idx).collect();
    assert_eq!(got_entities, expected_entities);
    assert_eq!(rb.args[23].instance_count, 1);
}
