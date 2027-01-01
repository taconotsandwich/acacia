use super::*;
use acacia_core::engine::ToGlam;

#[test]
fn native_cut_suppresses_only_its_views_object_motion() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check_cut_motion(&gpu);
    }
}

#[test]
fn portable_cut_suppresses_only_its_views_object_motion() {
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        check_cut_motion(&gpu);
    }
}

fn check_cut_motion(gpu: &GpuDevice) {
    let (mut app, target, camera) = composed_mixed_app(gpu, false, &[("motion-vectors-test", TEST_SHADERS)], true, 1);
    look_orthographically(&mut app, camera);
    let second = app.world.spawn();
    let mut second_camera = app.world.get_component::<Camera3D>(camera).unwrap().clone();
    second_camera.set_priority(second_camera.priority() + 1);
    let base = *app.world.get_component::<WorldTransform3D>(camera).unwrap();
    let pose = acacia_ecs::engine::world_transform_3d(
        base.position().to_glam() + Vec3::new(SIZE as f32, 0.0, 0.0),
        base.rotation().to_glam(),
        base.scale().to_glam(),
    );
    app.world.add_component(second, second_camera);
    app.world.add_component(second, pose);
    install_probe(&mut app, gpu);
    let second_output = app.world.resource_mut::<TextureStore>().create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        )
        .with_label("uncut camera motion"),
    );
    app.world
        .resource_mut::<MotionProbe>()
        .outputs
        .insert(second, second_output);
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");
    let moving = [
        spawn_cube(&mut app, unlit_blue(), Vec2::new(4.75, 8.25)),
        spawn_cube(&mut app, glowing_blue(), Vec2::new(4.75, 40.25)),
        spawn_cube(&mut app, unlit_blue(), Vec2::new(68.75, 8.25)),
        spawn_cube(&mut app, glowing_blue(), Vec2::new(68.75, 40.25)),
    ];
    render_probed(&mut app, &target, gpu);
    for &entity in &moving {
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() + Vec3::X * 4.0,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
    }
    app.world
        .resource_mut::<acacia_render::ViewHistoryStore>()
        .cut_camera(camera);
    clear_other_probe(&app, gpu, second_output);
    let (_, cut) = render_probed(&mut app, &target, gpu);
    let other = read_other_probe(&app, gpu, second_output);
    for row in ROWS {
        let at = ((row * SIZE + 16) * 4) as usize;
        assert_eq!(other[at + 3], 255, "uncut-view probe must run");
        assert_eq!(other[at + 2], 255, "another camera must keep object motion");
        assert!(
            other[at].abs_diff(191) <= 2,
            "uncut camera retains four pixels of motion"
        );
    }
    for row in ROWS {
        let at = ((row * SIZE + 16) * 4) as usize;
        assert_eq!(cut[at + 3], 255, "cut-view probe must run");
        assert_eq!(cut[at + 2], 0, "cut view must not inherit explicit object motion");
    }
    for &entity in &moving {
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() + Vec3::X * 4.0,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
    }
    let (_, ordinary) = render_probed(&mut app, &target, gpu);
    for row in ROWS {
        let at = ((row * SIZE + 16) * 4) as usize;
        assert_eq!(
            ordinary[at + 2],
            255,
            "ordinary movement after the cut still writes motion"
        );
        assert!(ordinary[at].abs_diff(191) <= 2);
    }
}

fn clear_other_probe(app: &App, gpu: &GpuDevice, output: GpuTextureId) {
    let textures = app.world.resource::<TextureStore>();
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: textures.texture(output).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &vec![0; (SIZE * SIZE * 4) as usize],
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
}

fn read_other_probe(app: &App, gpu: &GpuDevice, output: GpuTextureId) -> Vec<u8> {
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}
