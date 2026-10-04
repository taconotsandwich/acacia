use acacia_api_desc as desc;
use acacia_ecs::World;
use acacia_navigation2d::{
    register_nav_mesh_obstacle_2d_descriptor, NavMeshAgent2D, NavMeshObstacle2D,
};
use acacia_node::NodeComponentRegistry;
use acacia_scripting_core::ffi::access::{read_component, write_component_or_report};
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use glam::Vec2;

struct WorldPointerGuard;

impl Drop for WorldPointerGuard {
    fn drop(&mut self) {
        clear_world_ptr();
    }
}

#[test]
fn scripting_access_mutates_navigation_agent_2d() {
    let mut world = World::new();
    world.register_enableable_component::<NavMeshAgent2D>("NavMeshAgent2D");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent2D::default());
    assert!(set_world_ptr(&mut world as *mut World));
    let _guard = WorldPointerGuard;

    let target = Vec2::new(3.0, 4.0);
    write_component_or_report::<NavMeshAgent2D, _>(
        entity,
        "entity has no NavMeshAgent2D",
        |agent| agent.set_destination(target),
    )
    .expect("the scripting bridge can mutate the moved component");

    assert_eq!(
        read_component::<NavMeshAgent2D, _>(entity, NavMeshAgent2D::destination).unwrap(),
        Some(target)
    );
}

#[test]
fn obstacle_descriptor_keeps_the_navigation2d_shape_key() {
    let mut registry = NodeComponentRegistry::new();
    register_nav_mesh_obstacle_2d_descriptor(&mut registry);
    let descriptor = registry
        .get_by_name("NavMeshObstacle2D")
        .expect("NavMeshObstacle2D descriptor");
    assert_eq!(
        descriptor.type_id,
        acacia_core::ComponentTypeId::of::<NavMeshObstacle2D>()
    );
    let shape = descriptor
        .component_descriptor
        .fields
        .iter()
        .find(|field| field.name == "shape")
        .expect("shape field");
    let desc::FieldType::Custom { descriptor } = &shape.ty else {
        panic!("shape should be a custom descriptor");
    };
    assert_eq!(
        descriptor.key.as_str(),
        "acacia.navigation2d.ObstacleShape2D"
    );
}
