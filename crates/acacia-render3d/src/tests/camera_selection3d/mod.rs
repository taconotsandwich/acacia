use super::*;
use acacia_render::camera::CameraRenderType;

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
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
    world.add_component(entity, GlobalTransform3D::identity());
    entity
}

fn main_entity(world: &World) -> Option<Entity> {
    main_camera3d(world).map(|(entity, _, _)| entity)
}

fn render_entity(world: &World) -> Option<Entity> {
    render_camera3d(world).map(|(entity, _, _)| entity)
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

    let selected = select_main_camera3d(candidates).map(|(entity, _, ())| entity);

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
    assert!(!world.set_instance_enabled_by_id(
        drawn,
        acacia_core::ComponentTypeId::of::<GlobalTransform3D>(),
        0,
        false
    ));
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
