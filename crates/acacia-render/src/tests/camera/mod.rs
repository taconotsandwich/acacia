use super::*;

const LEFT_HALF: CameraViewport = CameraViewport {
    x: 0.0,
    y: 0.0,
    width: 0.5,
    height: 1.0,
};

fn left_half_camera(_: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
    viewports.insert(Entity::new(1, 1), LEFT_HALF);
}

#[test]
fn collected_viewports_are_the_registered_providers_and_nothing_older() {
    let mut world = World::new();
    let mut providers = CameraViewportProviders::new();
    providers.register_viewport_provider(left_half_camera);
    world.insert_resource(providers);

    let mut viewports = HashMap::from([(Entity::new(2, 1), CameraViewport::FULL)]);
    collect_camera_viewports(&world, &mut viewports);

    assert_eq!(viewports, HashMap::from([(Entity::new(1, 1), LEFT_HALF)]));
}

#[test]
fn without_providers_no_viewport_is_collected() {
    let world = World::new();
    let mut viewports = HashMap::from([(Entity::new(2, 1), CameraViewport::FULL)]);
    collect_camera_viewports(&world, &mut viewports);

    assert!(viewports.is_empty());
}
