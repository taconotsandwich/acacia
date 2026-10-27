use super::*;
use acacia_light3d::shadow::LightShadowSlots;

pub(super) fn check_co_resident_components(mut world: World) {
    let entity = world.spawn();
    world.add_component(
        entity,
        RectLight {
            casts_shadows: false,
            ..Default::default()
        },
    );
    world.add_component(entity, DiscLight::default());
    world.add_component(entity, GlobalTransform3D::identity());
    let slot = |light_index, start| LightShadowSlots {
        light: entity,
        light_index,
        start,
        count: 1,
    };
    world.insert_resource(ShadowState {
        light_slots: vec![slot(1, 11)],
        ..Default::default()
    });
    let records = |lights: &[GpuLight3D]| {
        lights
            .iter()
            .map(|light| {
                (
                    light.direction_type[3],
                    light.spot_angles[2],
                    light.spot_angles[3],
                )
            })
            .collect::<Vec<_>>()
    };
    let disabled_rect = records(&read_uploaded_lights(&mut world));

    world
        .get_component_mut::<RectLight>(entity)
        .unwrap()
        .casts_shadows = true;
    world
        .resource_mut::<ShadowState>()
        .light_slots
        .insert(0, slot(0, 5));
    let both_enabled = records(&read_uploaded_lights(&mut world));

    // Upload must still honor the current authoring flags if prepared state
    // survives while a light is disabled between the two prepare systems.
    world
        .get_component_mut::<RectLight>(entity)
        .unwrap()
        .casts_shadows = false;
    world
        .get_component_mut::<DiscLight>(entity)
        .unwrap()
        .casts_shadows = false;
    let both_disabled = records(&read_uploaded_lights(&mut world));

    assert_eq!(
        (disabled_rect, both_enabled, both_disabled),
        (
            vec![(3.0, SHADOW_SLOT_DISABLED, 0.0), (4.0, 11.0, 1.0)],
            vec![(3.0, 5.0, 1.0), (4.0, 11.0, 1.0)],
            vec![
                (3.0, SHADOW_SLOT_DISABLED, 0.0),
                (4.0, SHADOW_SLOT_DISABLED, 0.0)
            ],
        ),
        "each uploaded component owns its prepared run and current casts policy"
    );
}
