use acacia_core::engine::EntityBits;
use std::cmp::Ordering;

use acacia_core::{AssetId, Color, ComponentTypeId, Entity, Rect, Vector2};
use acacia_ecs::{World, WorldTransform2D};
use acacia_loader::Handle;
use glam::Vec2;

use crate::camera_selection::{active_camera_2d_with_transform, active_render_camera_2d, compare_camera2d_candidates};
use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize, active_camera_2d_background};
use crate::parallax::{ParallaxOffset, parallax_offset_system};
use crate::render_feature::collect_sprites;
use crate::renderer::SpriteRenderer;
use crate::sort::{IsometricSort, ParallaxLayer, YSort};
use crate::sprite_asset::{Sprite, TextureAtlas};
use crate::view_uniform::sprite_view_data;

#[derive(acacia_ecs::Component)]
#[component(clone = never)]
struct DifferentCameraArchetype;

struct CameraFixture {
    world: World,
    lower: Entity,
    higher: Entity,
    lower_position: Vec2,
    lower_background: Color,
}

fn transform(position: Vec2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(position, 0.0, glam::Vec2::ONE)
}

fn camera(clear_color: Color, priority: i32) -> Camera2D {
    Camera2D {
        clear_color,
        priority,
        ..Camera2D::default()
    }
}

fn equal_priority_camera_fixture() -> CameraFixture {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<DifferentCameraArchetype>("DifferentCameraArchetype");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(10.0));

    let lower_position = Vec2::new(2.0, 3.0);
    let lower_background = Color::new(0.1, 0.2, 0.3, 1.0);
    let lower = world.spawn();
    world.add_component(lower, camera(lower_background, 7));
    world.add_component(lower, transform(lower_position));
    world.add_component(lower, DifferentCameraArchetype);

    let higher = world.spawn();
    world.add_component(higher, camera(Color::new(0.8, 0.7, 0.6, 1.0), 7));
    world.add_component(higher, transform(Vec2::new(50.0, 60.0)));

    assert!(lower.index() < higher.index());
    CameraFixture {
        world,
        lower,
        higher,
        lower_position,
        lower_background,
    }
}

fn camera_iteration_order(world: &World) -> Vec<Entity> {
    let camera = ComponentTypeId::of::<Camera2D>();
    let transform = ComponentTypeId::of::<WorldTransform2D>();
    world
        .archetypes()
        .tables()
        .filter(|table| table.has_component(camera) && table.has_component(transform))
        .flat_map(|table| table.rows().map(|(_, entity)| entity))
        .collect()
}

fn loaded_sprite() -> Handle<Sprite> {
    let atlas = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas);
    acacia_loader::engine::handle_set_loaded(
        &atlas,
        TextureAtlas {
            width: 64,
            height: 64,
            ..TextureAtlas::default()
        },
    );
    let sprite = Handle::<Sprite>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&sprite);
    acacia_loader::engine::handle_set_loaded(
        &sprite,
        crate::engine::sprite_from_atlas(
            atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
            Vec2::splat(0.5),
            100.0,
        ),
    );
    sprite
}

#[test]
fn camera_candidate_order_prefers_priority_then_lower_index() {
    let low_index = Entity::new(2, 1);
    let high_index = Entity::new(9, 1);
    let priority_7 = camera(Color::BLACK, 7);
    let priority_8 = camera(Color::BLACK, 8);

    assert_eq!(
        compare_camera2d_candidates(low_index, &priority_7, high_index, &priority_7),
        Ordering::Greater
    );
    assert_eq!(
        compare_camera2d_candidates(high_index, &priority_8, low_index, &priority_7),
        Ordering::Greater
    );
}

#[test]
fn equal_priority_cameras_keep_render2d_consumers_in_sync_across_archetypes() {
    let CameraFixture {
        mut world,
        lower,
        higher,
        lower_position,
        lower_background,
    } = equal_priority_camera_fixture();

    assert_eq!(camera_iteration_order(&world), vec![higher, lower]);
    assert_eq!(
        active_camera_2d_with_transform(&world).map(|(entity, _, _)| entity),
        Some(lower)
    );
    assert_eq!(active_camera_2d_background(&world), Some(lower_background));

    let screen = *world.resource::<ScreenSize>();
    let ppu = *world.resource::<PixelsPerUnit>();
    let camera = active_render_camera_2d(&world).expect("an active camera");
    let (view, _) = sprite_view_data(&camera, &screen, &crate::Render2DSettings::from_ppu(ppu), None);
    assert_eq!(view.entity, Some(lower));

    let sprite = world.spawn();
    world.add_component(sprite, crate::engine::sprite_renderer_from_handle(loaded_sprite()));
    world.add_component(sprite, transform(lower_position));
    assert_eq!(collect_sprites(&world).sprites.len(), 1);

    let parallax = world.spawn();
    world.add_component(
        parallax,
        ParallaxLayer::default()
            .with_scroll_factor(Vector2::new(0.5, 0.25))
            .unwrap(),
    );
    world.add_component(parallax, transform(Vec2::ZERO));
    parallax_offset_system(&mut world);
    assert_eq!(
        world
            .get_component::<ParallaxOffset>(parallax)
            .map(|offset| offset.offset),
        Some(lower_position * Vec2::new(0.5, 0.75))
    );
}

#[cfg(feature = "lighting-2d")]
#[test]
fn equal_priority_light2d_viewport_agrees_across_archetypes() {
    use acacia_light2d::{LightActive2D, LightViewport2D};

    let CameraFixture {
        mut world,
        lower,
        higher,
        lower_position,
        ..
    } = equal_priority_camera_fixture();
    assert_eq!(camera_iteration_order(&world), vec![higher, lower]);
    world.insert_resource(LightActive2D);
    world.insert_resource(LightViewport2D::default());

    crate::camera_jobs::prepare_render2d_output(&mut world);

    let viewport = world.resource::<LightViewport2D>();
    assert_eq!(viewport.cam_uniform[0], lower_position.x);
    assert_eq!(viewport.cam_uniform[1], lower_position.y);
}

#[test]
fn window_main_camera_2d_skips_render_texture_inactive_and_untransformed_cameras() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    let mut textures = acacia_gpu::RuntimeRenderTextureRegistry::new();
    let rt = textures
        .create(64, 64, acacia_gpu::TextureFormat::Rgba8UnormSrgb)
        .expect("render texture");
    world.insert_resource(textures);

    let frame_low = world.spawn();
    world.add_component(frame_low, camera(Color::BLACK, 1));
    world.add_component(frame_low, transform(Vec2::ZERO));

    let frame_tie = world.spawn();
    world.add_component(frame_tie, camera(Color::BLACK, 1));
    world.add_component(frame_tie, transform(Vec2::ZERO));

    let inactive = world.spawn();
    world.add_component(inactive, camera(Color::BLACK, 10));
    world.add_component(inactive, transform(Vec2::ZERO));
    world.set_active(inactive, false);

    let no_transform = world.spawn();
    world.add_component(no_transform, camera(Color::BLACK, 11));

    let to_texture = world.spawn();
    world.add_component(
        to_texture,
        camera(Color::BLACK, 20)
            .with_target_texture(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(
                rt.value(),
            )))
            .unwrap(),
    );
    world.add_component(to_texture, transform(Vec2::ZERO));

    // Per-kind active_camera_2d keeps including render-texture cameras.
    assert_eq!(crate::active_camera_2d(&world).map(|(e, _)| e), Some(to_texture));
    assert_eq!(
        active_camera_2d_with_transform(&world).map(|(e, _, _)| e),
        Some(to_texture)
    );
    // Window main camera skips render-texture, inactive, and untransformed cameras
    // and prefers lower entity index on equal priority.
    assert_eq!(
        crate::camera_selection::window_main_camera_2d(&world),
        Some((frame_low, 1))
    );

    // ExclusiveCamera2D overrides selection, and admits nothing if targeting a texture.
    world.insert_resource(crate::ExclusiveCamera2D(frame_tie));
    assert_eq!(
        crate::camera_selection::window_main_camera_2d(&world),
        Some((frame_tie, 1))
    );
    world.insert_resource(crate::ExclusiveCamera2D(to_texture));
    assert_eq!(crate::camera_selection::window_main_camera_2d(&world), None);
}
