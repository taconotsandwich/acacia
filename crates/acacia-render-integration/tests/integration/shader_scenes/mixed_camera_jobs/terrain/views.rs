use super::*;
use acacia_core::engine::ToGlam;

use acacia_core::Entity;
use acacia_gpu::GpuTextureId;
use acacia_render::FrameTarget;

const SECONDARY_CENTRE: Vec2 = Vec2::new(2048.0, 0.0);
const SEPARATED_TERRAINS: Extra = Extra {
    registries: TERRAIN_REGISTRIES,
    setup: |app| {
        add_terrain(
            app,
            64,
            &[(Vec2::ZERO, HEIGHT_RANGE), (SECONDARY_CENTRE, (-100.0, -80.0))],
        );
    },
};

fn separated_outputs(gpu: &GpuDevice) -> (App, FrameTarget, GpuTextureId, Entity, Entity) {
    let (mut app, target, primary, _) = world_space_app(gpu, 1, glowing_blue(), SEPARATED_TERRAINS);
    show_lod_overlay_only(&mut app);
    app.world
        .get_component_mut::<Camera3D>(primary)
        .unwrap()
        .set_priority(20);
    let mut camera = app.world.get_component::<Camera3D>(primary).unwrap().clone();
    camera.set_priority(0);
    let transform = *app.world.get_component::<WorldTransform3D>(primary).unwrap();
    let transform = acacia_ecs::engine::world_transform_3d(
        transform.position().to_glam() + Vec3::X * SECONDARY_CENTRE.x,
        transform.rotation().to_glam(),
        transform.scale().to_glam(),
    );
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
    let render_texture = runtime_render_textures
        .create_with_gpu(
            SIZE,
            SIZE,
            acacia_gpu::TextureFormat::Rgba8UnormSrgb,
            gpu,
            &mut app.world.resource_mut::<TextureStore>(),
        )
        .expect("secondary terrain target");
    let texture =
        acacia_gpu::engine::RuntimeRenderTextureState::of(runtime_render_textures.get(render_texture).unwrap())
            .color_texture
            .unwrap();
    app.world.insert_resource(runtime_render_textures);
    camera
        .set_target_texture(acacia_core::engine::texture_ref_from_parts(
            acacia_core::engine::TextureRefParts::RuntimeRenderTexture(render_texture.value()),
        ))
        .unwrap();
    let secondary = app.world.spawn();
    app.world.add_component(secondary, camera);
    app.world.add_component(secondary, transform);
    (app, target, texture, primary, secondary)
}

fn texture_pixels(app: &App, gpu: &GpuDevice, texture: GpuTextureId) -> Vec<u8> {
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(texture).unwrap(),
        SIZE,
        SIZE,
    ))
}

fn assert_visible_terrain(image: &[u8]) {
    let pink: Vec<usize> = image
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, pixel)| {
            pixel[0].abs_diff(249) <= 2 && pixel[1].abs_diff(149) <= 2 && pixel[2].abs_diff(149) <= 2 && pixel[3] == 255
        })
        .map(|(index, _)| index)
        .collect();
    assert!(
        pink.len() > 128,
        "a positive terrain region is required, got {} pixels",
        pink.len()
    );
    let first_row = pink[0] / SIZE as usize;
    assert!(
        first_row > SIZE as usize / 2 && first_row + 2 < SIZE as usize,
        "the finite terrain edge must be visible below the horizon: row {first_row}"
    );
}

#[test]
fn terrain_outputs_match_independent_views_in_both_orders_and_after_secondary_motion() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, texture, primary, secondary) = separated_outputs(&gpu);
    let primary_image = render(&mut app, &target, &gpu);
    let secondary_image = texture_pixels(&app, &gpu, texture);
    assert_visible_terrain(&primary_image);
    assert_visible_terrain(&secondary_image);
    assert_ne!(
        primary_image, secondary_image,
        "different terrain heights and camera positions distinguish the outputs"
    );

    app.world.set_component_enabled::<Camera3D>(primary, false);
    app.run_frame(FrameExecution::UpdateAndRender);
    let secondary_alone = texture_pixels(&app, &gpu, texture);
    assert_visible_terrain(&secondary_alone);
    assert_eq!(
        secondary_image, secondary_alone,
        "secondary matches its independent view"
    );

    app.world.set_component_enabled::<Camera3D>(primary, true);
    app.world
        .get_component_mut::<Camera3D>(primary)
        .unwrap()
        .set_priority(-20);
    app.world
        .get_component_mut::<Camera3D>(secondary)
        .unwrap()
        .set_priority(20);
    let reversed_primary = render(&mut app, &target, &gpu);
    let reversed_secondary = texture_pixels(&app, &gpu, texture);
    assert_eq!(
        primary_image, reversed_primary,
        "primary is independent of output order"
    );
    assert_eq!(
        secondary_image, reversed_secondary,
        "secondary is independent of output order"
    );
    let mut wt = app.world.get_component_mut::<WorldTransform3D>(secondary).unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(
        wt.position().to_glam() + Vec3::new(180.0, 20.0, 0.0),
        wt.rotation().to_glam(),
        wt.scale().to_glam(),
    );
    let still_primary = render(&mut app, &target, &gpu);
    let moved_secondary = texture_pixels(&app, &gpu, texture);
    assert_visible_terrain(&moved_secondary);
    assert_eq!(
        primary_image, still_primary,
        "secondary motion cannot move the primary view"
    );
    assert_ne!(
        secondary_image, moved_secondary,
        "the finite terrain region actually moved"
    );
    app.world.set_component_enabled::<Camera3D>(primary, false);
    app.run_frame(FrameExecution::UpdateAndRender);
    let moved_alone = texture_pixels(&app, &gpu, texture);
    assert_eq!(
        moved_secondary, moved_alone,
        "moved secondary matches its independent view"
    );
}
