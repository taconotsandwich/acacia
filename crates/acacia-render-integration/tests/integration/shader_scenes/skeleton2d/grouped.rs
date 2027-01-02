//! A skeleton and sprites that one `SortingGroup` sorts together.

use acacia_animation2d::SkeletonRenderer;
use acacia_animation2d::skeleton::{SkeletonPose2D, SlotBlendMode};
use acacia_app::{App, SortOrder};
use acacia_core::{AssetId, Color, Entity, Rect, Vector2};
use acacia_ecs::{Parent, Transform2D};
use acacia_gpu::GpuDevice;
use acacia_render2d::{SortingGroup, Sprite, SpriteAlphaEncoding, SpriteRenderer};
use acacia_rhi::TextureFormat;
use acacia_shader_test_support::{SIZE, loaded};
use glam::Vec2;

use super::{make_atlas_from_rgba, render_pixels, single_region_skeleton, skeleton_2d_app, spawn_camera_2d};

fn solid_sprite(app: &mut App, gpu: &GpuDevice, color: [u8; 4], size: f32) -> Sprite {
    let atlas = make_atlas_from_rgba(
        app,
        gpu,
        &color.repeat((SIZE * SIZE) as usize),
        SpriteAlphaEncoding::Premultiplied,
    );
    acacia_render2d::engine::sprite_from_atlas(atlas, Rect::new(0.0, 0.0, size, size), Vec2::splat(0.5), 1.0)
}

fn spawn_sprite(app: &mut App, sprite: Sprite, order: i16) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_render2d::engine::sprite_renderer_from_handle(loaded(sprite)).with_sort_order(SortOrder::new(order)),
    );
    app.world.add_component(entity, Transform2D::identity().to_world());
    entity
}

#[test]
fn a_skeleton_in_a_sorting_group_draws_among_its_sprites() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    const RED: [u8; 4] = [200, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 200, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 200, 255];

    let (mut app, output) = skeleton_2d_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
    app.world.register_component::<Parent>("Parent");
    spawn_camera_2d(&mut app, acacia_core::Color::BLACK, Vector2::ZERO);

    // Between the skeleton's own order and the group's.
    let outside = solid_sprite(&mut app, &gpu, [200, 200, 0, 255], 60.0);
    spawn_sprite(&mut app, outside, 3);

    let body = solid_sprite(&mut app, &gpu, GREEN, 24.0);
    let skeleton = single_region_skeleton(
        AssetId::new(),
        &body,
        Vec2::splat(24.0),
        Color::WHITE,
        None,
        SlotBlendMode::Normal,
        None,
    );
    let mut animator = acacia_animation2d::engine::animator_2d_new(skeleton.clone());
    *acacia_animation2d::engine::animator_2d_pose_mut(&mut animator) = SkeletonPose2D::new(&skeleton.get().unwrap());
    let character = app.world.spawn();
    app.world.add_component(character, animator);
    app.world.add_component(
        character,
        SkeletonRenderer::default().with_sort_order(SortOrder::new(1)),
    );
    app.world.add_component(character, Transform2D::identity().to_world());

    let back = solid_sprite(&mut app, &gpu, RED, 40.0);
    let back = spawn_sprite(&mut app, back, 0);
    let front = solid_sprite(&mut app, &gpu, BLUE, 8.0);
    let front = spawn_sprite(&mut app, front, 2);

    let group = app.world.spawn();
    app.world
        .add_component(group, SortingGroup::new().with_sort_order(SortOrder::new(5)));
    app.world.add_component(group, Transform2D::identity().to_world());
    for child in [back, character, front] {
        app.world.add_component(child, Parent(group));
    }

    let px = render_pixels(&mut app, &gpu, output);
    for (x, want, what) in [
        (32, BLUE, "the front sprite"),
        (40, GREEN, "the skeleton"),
        (48, RED, "the back sprite"),
        (56, [200, 200, 0, 255], "the sprite outside the group"),
    ] {
        let start = ((32 * SIZE + x) * 4) as usize;
        assert_eq!(&px[start..start + 4], &want, "{what} shows at x = {x}");
    }
}
