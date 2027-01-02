use super::*;
use acacia_core::Vector3;
use acacia_core::engine::EntityBits;
use acacia_render::camera::CameraRenderType;

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world
}

fn spawn_camera(world: &mut World, priority: i32) -> Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        Camera3D {
            priority,
            ..Camera3D::default()
        },
    );
    world.add_component(entity, WorldTransform3D::identity());
    entity
}

fn main_entity(world: &World) -> Option<Entity> {
    main_camera_3d(world).map(|(entity, _, _)| entity)
}

fn render_entity(world: &World) -> Option<Entity> {
    render_camera_3d(world).map(|(entity, _, _)| entity)
}

fn draw(world: &mut World, entity: Entity) {
    world.insert_resource(CurrentRenderCamera {
        entity: Some(entity),
        is_main: false,
        target_texture: None,
        kind: Some(acacia_render::CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
}

#[test]
fn main_camera_prefers_priority_then_lower_entity_index() {
    let mut world = world();
    let first = spawn_camera(&mut world, 1);
    let _second = spawn_camera(&mut world, 1);
    let _low = spawn_camera(&mut world, -1);

    assert_eq!(main_entity(&world), Some(first));
}

#[test]
fn main_camera_skips_inactive_disabled_and_overlay_cameras() {
    let mut world = world();
    let base = spawn_camera(&mut world, 0);
    let inactive = spawn_camera(&mut world, 5);
    world.set_active(inactive, false);
    let disabled = spawn_camera(&mut world, 6);
    world.set_component_enabled::<Camera3D>(disabled, false);
    let overlay = spawn_camera(&mut world, 7);
    world
        .get_component_mut::<Camera3D>(overlay)
        .expect("camera")
        .render_type = CameraRenderType::Overlay;

    assert_eq!(main_entity(&world), Some(base));
}

#[test]
fn render_camera_prefers_the_camera_being_drawn() {
    let mut world = world();
    let _main = spawn_camera(&mut world, 5);
    let drawn = spawn_camera(&mut world, 0);
    draw(&mut world, drawn);

    assert_eq!(render_entity(&world), Some(drawn));
}

#[test]
fn render_camera_falls_back_when_the_drawn_camera_became_inactive() {
    let mut world = world();
    let main = spawn_camera(&mut world, 5);
    let drawn = spawn_camera(&mut world, 0);
    draw(&mut world, drawn);
    world.set_active(drawn, false);

    assert_eq!(render_entity(&world), Some(main));
}

#[test]
fn select_main_camera_applies_the_main_camera_rule_to_given_candidates() {
    let overlay = Camera3D {
        priority: 8,
        render_type: CameraRenderType::Overlay,
        ..Camera3D::default()
    };
    let base = Camera3D {
        priority: 1,
        ..Camera3D::default()
    };
    let candidates = [
        (Entity::new(3, 0), overlay, ()),
        (Entity::new(2, 0), base.clone(), ()),
        (Entity::new(1, 0), base, ()),
    ];

    let selected = select_main_camera_3d(candidates).map(|(entity, _, ())| entity);

    assert_eq!(selected, Some(Entity::new(1, 0)));
}

#[test]
fn render_camera_falls_back_when_drawn_components_are_disabled() {
    let mut world = world();
    let main = spawn_camera(&mut world, 5);
    let drawn = spawn_camera(&mut world, 0);
    draw(&mut world, drawn);
    world.set_component_enabled::<Camera3D>(drawn, false);
    assert_eq!(render_entity(&world), Some(main));
    world.set_component_enabled::<Camera3D>(drawn, true);
    assert!(!world.set_instance_enabled_by_id(drawn, acacia_core::ComponentTypeId::of::<WorldTransform3D>(), 0, false));
    assert_eq!(render_entity(&world), Some(drawn));
}

#[test]
fn an_exclusive_camera_is_the_main_and_render_camera_over_higher_priorities() {
    let mut world = world();
    let named = spawn_camera(&mut world, 0);
    let authored = spawn_camera(&mut world, 9);
    world.insert_resource(ExclusiveCamera3D(named));
    draw(&mut world, authored);

    assert_eq!(main_entity(&world), Some(named));
    assert_eq!(render_entity(&world), Some(named));
}

#[test]
fn a_disabled_exclusive_camera_leaves_no_camera_to_render() {
    let mut world = world();
    let named = spawn_camera(&mut world, 0);
    let authored = spawn_camera(&mut world, 9);
    world.insert_resource(ExclusiveCamera3D(named));
    world.set_component_enabled::<Camera3D>(named, false);

    assert_eq!(main_entity(&world), None);
    world.remove_resource::<ExclusiveCamera3D>();
    assert_eq!(main_entity(&world), Some(authored));
}

#[test]
fn probe_snapshot_is_scoped_and_missing_or_mismatched_faces_never_use_primary() {
    let mut world = world();
    let main = spawn_camera(&mut world, 3);
    let probe = world.spawn();
    world.add_component(probe, WorldTransform3D::identity());
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: acacia_render::CameraClearMode::Sky,
        clears_color: true,
        clears_depth: true,
        draws_sky: true,
        environment_effects: acacia_render::EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        capture: true,
        motion_vectors: false,
        jitters: false,
    });
    draw(&mut world, probe);
    assert_eq!(render_entity(&world), None);
    let target_ref =
        acacia_core::engine::texture_ref_from_parts(acacia_core::engine::TextureRefParts::RuntimeRenderTexture(7));
    let camera = Camera3D {
        target_texture: target_ref,
        ..Default::default()
    };
    let transform =
        acacia_ecs::engine::world_transform_3d(glam::Vec3::new(2.0, 3.0, 4.0), glam::Quat::IDENTITY, glam::Vec3::ONE);
    let view = crate::current_render_view_from_camera_3d(probe, &camera, &transform, Some(7));
    world.resource_mut::<CurrentRenderCamera>().target_texture = Some(7);
    world.insert_resource(view);
    world.insert_resource(CaptureCamera3D {
        entity: probe,
        camera,
        transform,
    });
    let (entity, camera, got_transform) = render_camera_3d(&world).unwrap();
    assert_eq!(entity, probe);
    assert_eq!(got_transform, transform);
    assert_eq!(camera.target_texture, target_ref);
    assert!(world.get_component::<Camera3D>(probe).is_none());
    assert_eq!(
        world.get_component::<WorldTransform3D>(probe).unwrap().position(),
        Vector3::ZERO
    );
    world.resource_mut::<CurrentRenderCamera>().target_texture = Some(8);
    assert_eq!(render_entity(&world), None);
    world.resource_mut::<CurrentRenderCamera>().target_texture = Some(7);
    world.resource_mut::<CurrentRenderView>().entity = Some(main);
    assert_eq!(render_entity(&world), None);
    world.insert_resource(view);
    world.resource_mut::<CurrentRenderView>().unjittered_view_projection = glam::Mat4::IDENTITY;
    assert_eq!(render_entity(&world), None);
    world.remove_resource::<CaptureCamera3D>();
    draw(&mut world, main);
    assert_eq!(
        render_entity(&world),
        Some(main),
        "authored camera captures retain selection"
    );
    world.resource_mut::<CurrentRenderCameraOutput>().capture = false;
    assert_eq!(
        render_entity(&world),
        Some(main),
        "the following normal output uses its camera"
    );
}

#[test]
fn active_camera_frustum_uses_current_3d_view_and_rejects_2d() {
    let mut world = world();
    let entity = spawn_camera(&mut world, 1);
    let camera = world.get_component::<Camera3D>(entity).unwrap().clone();
    let transform = *world.get_component::<WorldTransform3D>(entity).unwrap();

    // Without CurrentRenderView, falls back to canonical render_camera_3d.
    let (render_frustum, view_proj) = render_camera_3d_frustum(&world);
    assert_eq!(
        view_proj,
        (camera.view_matrix(&transform) * camera.projection_matrix()).to_glam()
    );
    assert_eq!(render_frustum, camera.frustum(&transform));
    assert_eq!(active_camera_frustum(&world).unwrap(), render_frustum);

    // With World3D view, uses unjittered_view_projection.
    let mut view = crate::current_render_view_from_camera_3d(entity, &camera, &transform, None);
    view.jitter = glam::Vec2::new(0.01, -0.02);
    view.view_projection =
        view.jitter_projection(camera.projection_matrix().to_glam()) * camera.view_matrix(&transform).to_glam();
    world.insert_resource(view);
    assert_eq!(
        active_camera_frustum(&world).unwrap(),
        acacia_core::Frustum::from_view_proj(view.unjittered_view_projection.to_script()),
    );

    // A World2D output has no 3D frustum.
    world.resource_mut::<CurrentRenderView>().space = acacia_render::RenderViewSpace::World2D;
    assert!(active_camera_frustum(&world).is_none());
}

#[test]
fn window_main_camera_3d_skips_render_texture_overlay_inactive_and_untransformed_cameras() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

    let mut world = world();
    let mut textures = acacia_gpu::RuntimeRenderTextureRegistry::new();
    let rt = textures
        .create(64, 64, acacia_gpu::TextureFormat::Rgba8UnormSrgb)
        .expect("render texture");
    world.insert_resource(textures);

    let frame_low = spawn_camera(&mut world, 2);
    let frame_tie = spawn_camera(&mut world, 2);

    let inactive = spawn_camera(&mut world, 10);
    world.set_active(inactive, false);

    let overlay = spawn_camera(&mut world, 11);
    world.get_component_mut::<Camera3D>(overlay).unwrap().render_type = CameraRenderType::Overlay;

    let no_transform = world.spawn();
    world.add_component(
        no_transform,
        Camera3D {
            priority: 12,
            ..Camera3D::default()
        },
    );

    let to_texture = spawn_camera(&mut world, 20);
    world
        .get_component_mut::<Camera3D>(to_texture)
        .unwrap()
        .set_target_texture(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(
            rt.value(),
        )))
        .unwrap();

    // Per-kind main_camera_3d keeps including render-texture cameras.
    assert_eq!(main_entity(&world), Some(to_texture));
    // Window main camera skips render-texture, overlay, inactive, and untransformed
    // cameras and prefers lower entity index on equal priority.
    assert_eq!(window_main_camera_3d(&world), Some((frame_low, 2)));

    // ExclusiveCamera3D overrides selection, and admits nothing if targeting a texture.
    world.insert_resource(ExclusiveCamera3D(frame_tie));
    assert_eq!(window_main_camera_3d(&world), Some((frame_tie, 2)));
    world.insert_resource(ExclusiveCamera3D(to_texture));
    assert_eq!(window_main_camera_3d(&world), None);
}
