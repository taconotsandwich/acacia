use super::*;

#[test]
fn gpu_app_scene_renders_mesh_material_through_render_pipeline_system() {
    let mut app = App::new();
    if acacia_gpu::GpuPlugin::try_build(&mut app).is_err() {
        eprintln!("skipping GPU app scene test: no adapter available");
        return;
    }

    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 64;

    app.add_plugin(RenderGraphPlugin);
    app.add_resource(RenderGraph::new(WIDTH, HEIGHT));
    app.add_plugin(UnlitPlugin);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");

    let gpu = app
        .world
        .remove_resource::<acacia_gpu::GpuDevice>()
        .unwrap();
    let mut textures = app
        .world
        .remove_resource::<acacia_gpu::TextureStore>()
        .unwrap();
    let frame_target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT)
        .with_debug_readback()
        .create(&gpu, &mut textures);
    let output = frame_target.texture;
    app.world.insert_resource(gpu);
    app.world.insert_resource(textures);
    app.add_resource(frame_target);

    let material_id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        material_id,
        UnlitMaterial {
            base_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );

    let mesh_handle = Handle::new(AssetId::new());
    assert!(mesh_handle.set_loading());
    assert!(mesh_handle.set_loaded(acacia_mesh::primitives::cube_mesh()));

    let camera_entity = app.world.spawn();
    app.world.add_component(
        camera_entity,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 1.0,
                near: 0.1,
                far: 100.0,
            },
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );
    app.world.add_component(
        camera_entity,
        GlobalTransform3D {
            // Node forward is local +Z, so place the camera at -z and let it
            // look toward +Z at the mesh sitting on the origin.
            position: Vec3::new(0.0, 0.0, -3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );

    let mesh_entity = app.world.spawn();
    app.world.add_component(
        mesh_entity,
        MeshFilter {
            mesh: mesh_handle,
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        mesh_entity,
        MeshRenderer {
            material: material_id,
            casts_shadows: false,
            ..Default::default()
        },
    );
    app.world
        .add_component(mesh_entity, GlobalTransform3D::identity());

    app.run_once();

    let draw_lists = app.world.resource::<DrawLists>();
    assert_eq!(
        draw_lists.unlit.len(),
        1,
        "expected the ECS mesh renderer to be collected into the unlit draw list"
    );

    let pixels = read_rgba8_texture(
        app.world.resource::<acacia_gpu::GpuDevice>(),
        app.world.resource::<acacia_gpu::TextureStore>(),
        output,
        WIDTH,
        HEIGHT,
    );
    let center = pixel_at(&pixels, WIDTH, WIDTH / 2, HEIGHT / 2);
    let corner = pixel_at(&pixels, WIDTH, 2, 2);

    assert!(
        center[0] > 180 && center[1] < 80 && center[2] < 80,
        "expected center pixel to show the red ECS mesh, got {center:?}"
    );
    assert_pixel_near(corner, [0, 0, 0, 255], 3);
}
