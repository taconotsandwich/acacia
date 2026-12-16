use super::*;
use acacia_render::PlannedRenderView;
use glam::{Mat4, Vec2};

fn fixture(effects: Option<EnvironmentEffects>, sun: bool) -> World {
    let mut world = World::new();
    let entity = world.spawn();
    let state = CloudShadows {
        generation: 19,
        ..Default::default()
    };
    state.encoded.store(19, Ordering::Release);
    world.insert_resource(state);
    let mut pipeline = acacia_render::AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_material::AcaciaSkyFeature::default()));
    world.insert_resource(pipeline);
    world.insert_resource(FrameRenderViews(
        effects
            .into_iter()
            .map(|environment_effects| PlannedRenderView {
                camera_entity: Some(entity),
                inverse_view_projection: Mat4::IDENTITY,
                clip_margin: Vec2::ZERO,
                zones: None,
                environment_effects,
                capture: false,
            })
            .collect(),
    ));
    if sun {
        world.insert_resource(CloudShadowSun {
            entity,
            direction: Vec3::Y,
        });
    }
    world
}

fn assert_invalidated(world: &World) {
    let state = world.resource::<CloudShadows>();
    assert_eq!(state.generation, 20);
    assert_eq!(state.encoded.load(Ordering::Acquire), 0);
    assert!(state.fields.is_empty());
    assert!(state.dispatches.is_empty());
}

#[test]
fn absent_shadow_sun_is_a_no_op_without_a_gpu() {
    let mut world = fixture(Some(EnvironmentEffects::CLOUDS), false);
    assert!(prepare_frame(&mut world).is_ok());
    assert_invalidated(&world);
}

#[test]
fn no_eligible_receivers_is_a_no_op_without_a_gpu() {
    for effects in [None, Some(EnvironmentEffects::SKY)] {
        let mut world = fixture(effects, true);
        assert!(prepare_frame(&mut world).is_ok());
        assert_invalidated(&world);
    }
}

#[test]
fn active_shadow_sun_and_receiver_require_a_gpu_and_restore_the_owner_on_error() {
    let mut world = fixture(Some(EnvironmentEffects::CLOUDS), true);
    let error = prepare_frame(&mut world).unwrap_err();
    assert!(error.to_string().contains("requires a GPU"), "{error}");
    assert_invalidated(&world);
}

#[test]
fn cookie_sun_identity_follows_the_same_lowest_active_primary_and_cloud_lifecycle() {
    use acacia_ecs::WorldTransform3D;
    use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
    let mut world = World::new();
    let cloud = world.spawn();
    world.insert(
        cloud,
        crate::VolumetricClouds {
            casts_shadows: true,
            ..Default::default()
        },
    );
    let spawn = |world: &mut World, role| {
        let entity = world.spawn();
        world.insert(
            entity,
            DirectionalLight3D {
                atmosphere_light: role,
                ..Default::default()
            },
        );
        world.insert(entity, WorldTransform3D::default());
        entity
    };
    let unrelated = spawn(&mut world, AtmosphereLight::None);
    let first = spawn(&mut world, AtmosphereLight::Primary);
    let second = spawn(&mut world, AtmosphereLight::Primary);
    let secondary = spawn(&mut world, AtmosphereLight::Secondary);
    prepare_sun(&mut world);
    assert_eq!(world.resource::<CloudShadowSun>().entity, first);
    assert_ne!(first, unrelated);
    assert_ne!(first, secondary);
    assert_eq!(world.resource::<CloudShadowSun>().direction, Vec3::NEG_Z);
    assert!(world.set_component_enabled::<DirectionalLight3D>(first, false));
    prepare_sun(&mut world);
    assert_eq!(world.resource::<CloudShadowSun>().entity, second);
    assert!(world.set_component_enabled::<DirectionalLight3D>(second, false));
    prepare_sun(&mut world);
    assert!(world.get_resource::<CloudShadowSun>().is_none());
    assert!(world.set_component_enabled::<DirectionalLight3D>(first, true));
    world
        .get_component_mut::<crate::VolumetricClouds>(cloud)
        .unwrap()
        .casts_shadows = false;
    prepare_sun(&mut world);
    assert!(world.get_resource::<CloudShadowSun>().is_none());
    world
        .get_component_mut::<crate::VolumetricClouds>(cloud)
        .unwrap()
        .casts_shadows = true;
    prepare_sun(&mut world);
    assert_eq!(world.resource::<CloudShadowSun>().entity, first);
    assert!(world.set_component_enabled::<crate::VolumetricClouds>(cloud, false));
    prepare_sun(&mut world);
    assert!(world.get_resource::<CloudShadowSun>().is_none());
}

#[test]
fn disabled_shared_frame_producer_is_neutral_without_a_gpu() {
    let mut world = fixture(Some(EnvironmentEffects::CLOUDS), true);
    assert!(
        world
            .resource_mut::<acacia_render::AcaciaRenderPipeline>()
            .set_feature_enabled("acacia::sky", false)
    );
    assert!(prepare_frame(&mut world).is_ok());
    assert_invalidated(&world);
    assert!(!world.resource::<CloudShadows>().producer_scheduled);
}

#[test]
fn missing_owner_requires_both_producer_and_sun_before_failing() {
    let mut no_sun = fixture(Some(EnvironmentEffects::CLOUDS), false);
    no_sun.remove_resource::<CloudShadows>();
    assert!(prepare_frame(&mut no_sun).is_ok());

    let mut no_producer = fixture(Some(EnvironmentEffects::CLOUDS), true);
    no_producer.remove_resource::<CloudShadows>();
    assert!(
        no_producer
            .resource_mut::<acacia_render::AcaciaRenderPipeline>()
            .set_feature_enabled("acacia::sky", false)
    );
    assert!(prepare_frame(&mut no_producer).is_ok());
}
