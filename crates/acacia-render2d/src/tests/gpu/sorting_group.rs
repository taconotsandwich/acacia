use super::sprite_mask::{mask_world, pixel_at, solid_sprite};
use super::*;
use crate::renderer::SpriteRenderer;
use crate::sorting_group::SortingGroup;
use crate::sprite_mask::{SpriteMask, SpriteMaskInteraction};
use acacia_app::SortOrder;
use acacia_ecs::Parent;

#[test]
fn sorting_group_atomic_multi_atlas_nested_tie_break_and_scoped_mask() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    for allow_bindless in [true, false] {
        // 1. Atomic multi-atlas SortingGroup between bg (order 4) and fg (order 6),
        // plus disablement invalidation on a second frame.
        {
            let mut textures = TextureStore::new();
            let mut world = mask_world();
            let red = solid_sprite(&gpu, &mut textures, [255, 0, 0, 255], 16);
            let green = solid_sprite(&gpu, &mut textures, [0, 255, 0, 255], 16);
            let blue = solid_sprite(&gpu, &mut textures, [0, 0, 255, 255], 16);
            let yellow = solid_sprite(&gpu, &mut textures, [255, 255, 0, 255], 16);

            // Background (order 4, red) covers full 16x16.
            let bg = world.spawn();
            world.add_component(bg, SpriteRenderer::new(red).with_sort_order(SortOrder::new(4)));
            world.add_component(bg, acacia_ecs::Transform2D::identity().to_world());

            // Foreground (order 6, yellow) covers right half x in [8..16).
            let fg = world.spawn();
            world.add_component(fg, SpriteRenderer::new(yellow).with_sort_order(SortOrder::new(6)));
            world.add_component(
                fg,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vec2::new(4.0, 0.0))
                    .with_local_scale(Vec2::new(0.5, 1.0))
                    .to_world(),
            );

            // SortingGroup at order 5 with multi-atlas children:
            // child_low (order -50, blue) covers full 16x16;
            // child_high (order 100, green) covers bottom half (screen y in [8..16)).
            let group = world.spawn();
            world.add_component(group, SortingGroup::new().with_sort_order(SortOrder::new(5)));
            world.add_component(group, acacia_ecs::Transform2D::identity().to_world());

            let child_low = world.spawn();
            world.add_component(child_low, Parent(group));
            world.add_component(
                child_low,
                SpriteRenderer::new(blue).with_sort_order(SortOrder::new(-50)),
            );
            world.add_component(child_low, acacia_ecs::Transform2D::identity().to_world());

            let child_high = world.spawn();
            world.add_component(child_high, Parent(group));
            world.add_component(
                child_high,
                SpriteRenderer::new(green).with_sort_order(SortOrder::new(100)),
            );
            world.add_component(
                child_high,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vec2::new(0.0, -4.0))
                    .with_local_scale(Vec2::new(1.0, 0.5))
                    .to_world(),
            );

            let pixels =
                filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
            // Top-left (4, 4): child_low (-50) inside group (5) draws ON TOP of bg (4) -> blue.
            assert_eq!(
                pixel_at(&pixels, 16, 4, 4),
                [0, 0, 255, 255],
                "bindless={allow_bindless}: group above bg"
            );
            // Bottom-left (4, 12): child_high (100) draws ON TOP of child_low (-50) across atlases.
            assert_eq!(
                pixel_at(&pixels, 16, 4, 12),
                [0, 255, 0, 255],
                "bindless={allow_bindless}: intra-group painter order across atlases"
            );
            // Bottom-right (12, 12): fg (6) draws ON TOP of group (5) despite child_high order 100.
            assert_eq!(
                pixel_at(&pixels, 16, 12, 12),
                [255, 255, 0, 255],
                "bindless={allow_bindless}: group stays below fg"
            );

            // Disable SortingGroup on frame 2: child_high (100) now draws ON TOP of fg (6) -> green.
            world.set_component_enabled::<SortingGroup>(group, false);
            let pixels2 =
                filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
            assert_eq!(
                pixel_at(&pixels2, 16, 12, 12),
                [0, 255, 0, 255],
                "bindless={allow_bindless}: disabled SortingGroup releases child_high above fg"
            );
            // Top-left (4, 4): child_low (-50) now falls behind bg (4) -> red.
            assert_eq!(
                pixel_at(&pixels2, 16, 4, 4),
                [255, 0, 0, 255],
                "bindless={allow_bindless}: disabled SortingGroup releases child_low behind bg"
            );
        }

        // 2. Tied SortingGroups never interleave, nested SortingGroups preserve hierarchy,
        // and SpriteMask inside G_0 scopes strictly to G_0 without leaking to G_1.
        {
            let mut textures = TextureStore::new();
            let mut world = mask_world();
            let white = solid_sprite(&gpu, &mut textures, [255, 255, 255, 255], 16);
            let red = solid_sprite(&gpu, &mut textures, [255, 0, 0, 255], 16);
            let green = solid_sprite(&gpu, &mut textures, [0, 255, 0, 255], 16);
            let blue = solid_sprite(&gpu, &mut textures, [0, 0, 255, 255], 16);
            let cyan = solid_sprite(&gpu, &mut textures, [0, 255, 255, 255], 16);

            let g0 = world.spawn();
            world.add_component(g0, SortingGroup::new().with_sort_order(SortOrder::new(5)));
            world.add_component(g0, acacia_ecs::Transform2D::identity().to_world());

            let g1 = world.spawn();
            world.add_component(g1, SortingGroup::new().with_sort_order(SortOrder::new(5)));
            world.add_component(g1, acacia_ecs::Transform2D::identity().to_world());

            // Nested sub-group inside g0 at order 2, with a child at order 50 (red) on left half.
            let sub = world.spawn();
            world.add_component(sub, Parent(g0));
            world.add_component(sub, SortingGroup::new().with_sort_order(SortOrder::new(2)));
            world.add_component(sub, acacia_ecs::Transform2D::identity().to_world());

            let sub_child = world.spawn();
            world.add_component(sub_child, Parent(sub));
            world.add_component(sub_child, SpriteRenderer::new(red).with_sort_order(SortOrder::new(50)));
            world.add_component(
                sub_child,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vec2::new(-4.0, 0.0))
                    .with_local_scale(Vec2::new(0.5, 1.0))
                    .to_world(),
            );

            // Direct child of g0 at order 10 (green, VisibleInsideMask) + SpriteMask inside g0.
            let g0_mask = world.spawn();
            world.add_component(g0_mask, Parent(g0));
            world.add_component(g0_mask, SpriteMask::new(white));
            world.add_component(g0_mask, acacia_ecs::Transform2D::identity().to_world());

            let g0_direct = world.spawn();
            world.add_component(g0_direct, Parent(g0));
            world.add_component(
                g0_direct,
                SpriteRenderer::new(green)
                    .with_sort_order(SortOrder::new(10))
                    .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
            );
            world.add_component(
                g0_direct,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vec2::new(-4.0, 0.0))
                    .with_local_scale(Vec2::new(0.5, 1.0))
                    .to_world(),
            );

            // High-order child in g0 (500, cyan) and low-order child in g1 (-500, blue) on top-right.
            let g0_high = world.spawn();
            world.add_component(g0_high, Parent(g0));
            world.add_component(
                g0_high,
                SpriteRenderer::new(cyan.clone()).with_sort_order(SortOrder::new(500)),
            );
            world.add_component(
                g0_high,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vec2::new(4.0, 4.0))
                    .with_local_scale(Vec2::splat(0.5))
                    .to_world(),
            );

            let g1_low = world.spawn();
            world.add_component(g1_low, Parent(g1));
            world.add_component(g1_low, SpriteRenderer::new(blue).with_sort_order(SortOrder::new(-500)));
            world.add_component(
                g1_low,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vec2::new(4.0, 4.0))
                    .with_local_scale(Vec2::splat(0.5))
                    .to_world(),
            );

            // VisibleInsideMask child in g1 on bottom-right: g0's scoped mask must NOT reveal it.
            let g1_masked = world.spawn();
            world.add_component(g1_masked, Parent(g1));
            world.add_component(
                g1_masked,
                SpriteRenderer::new(cyan)
                    .with_sort_order(SortOrder::new(0))
                    .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
            );
            world.add_component(
                g1_masked,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vec2::new(4.0, -4.0))
                    .with_local_scale(Vec2::splat(0.5))
                    .to_world(),
            );

            let pixels =
                filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
            // Left (4, 8): g0_direct (order 10, masked inside g0) beats sub_child (sub 2, child 50).
            assert_eq!(
                pixel_at(&pixels, 16, 4, 8),
                [0, 255, 0, 255],
                "bindless={allow_bindless}: nested group order + g0 scoped mask"
            );
            // Top-right (12, 4): g1_low (-500) draws ON TOP of g0_high (500) with no interleaving.
            assert_eq!(
                pixel_at(&pixels, 16, 12, 4),
                [0, 0, 255, 255],
                "bindless={allow_bindless}: tied SortingGroups must not interleave"
            );
            // Bottom-right (12, 12): g1_masked stays hidden after g0's scoped mask decrements.
            assert_eq!(
                pixel_at(&pixels, 16, 12, 12),
                [0, 0, 0, 255],
                "bindless={allow_bindless}: g0 scoped SpriteMask must not leak into g1"
            );
        }
    }
}
