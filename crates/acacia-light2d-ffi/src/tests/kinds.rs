use super::*;

#[test]
fn each_kind_reads_and_writes_only_its_own_component() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, PointLight2D::default().with_intensity(4.0).unwrap());
    world.add_component(entity, SpotLight2D::default().with_intensity(5.0).unwrap());
    world.add_component(entity, DirectionalLight2D::default().with_intensity(2.0).unwrap());
    enter_world(&mut world, |scope| {
        let mut directional_data = directional(entity.into());
        assert_eq!(directional_data.intensity, 2.0);
        assert_eq!(point(entity.into()).intensity, 4.0);
        assert_eq!(spot(entity.into()).intensity, 5.0);
        directional_data.intensity = 3.0;
        assert_eq!(
            acacia_directional_light2d_set(entity.into(), Some(&directional_data)),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<DirectionalLight2D>(entity).unwrap().intensity(),
                3.0
            );
            assert_eq!(world.get_component::<PointLight2D>(entity).unwrap().intensity(), 4.0);
            assert_eq!(world.get_component::<SpotLight2D>(entity).unwrap().intensity(), 5.0);
        });
        let mut out = encode_ambient(&AmbientLight::default());
        assert_eq!(
            acacia_ambient_light_get(entity.into(), Out::from(&mut out)),
            StatusCode::ComponentNotFound
        );
    })
    .expect("no world is bound");
}

/// Every light set leaves an entity without the kind as it was, both in an
/// immediate call and in a deferred one that is flushed.
#[test]
fn a_light_set_without_the_kind_fails_and_adds_nothing() {
    let mut world = setup_world();
    let entity = world.spawn();
    let point_data = encode_point(&PointLight2D::default());
    let spot_data = encode_spot(&SpotLight2D::default());
    let directional_data = encode_directional(&DirectionalLight2D::default());
    let ambient_data = encode_ambient(&AmbientLight::default());
    enter_world(&mut world, |scope| {
        for deferred in [false, true] {
            if deferred {
                enter_deferred();
                begin_script_overlay();
            }
            let sets: [(&dyn Fn() -> StatusCode, &str); 4] = [
                (
                    &|| acacia_point_light2d_set(entity.into(), Some(&point_data)),
                    "entity has no PointLight2D component",
                ),
                (
                    &|| acacia_spot_light2d_set(entity.into(), Some(&spot_data)),
                    "entity has no SpotLight2D component",
                ),
                (
                    &|| acacia_directional_light2d_set(entity.into(), Some(&directional_data)),
                    "entity has no DirectionalLight2D component",
                ),
                (
                    &|| acacia_ambient_light_set(entity.into(), Some(&ambient_data)),
                    "entity has no AmbientLight component",
                ),
            ];
            for (set, message) in sets {
                assert_eq!(set(), StatusCode::ComponentNotFound, "{message}");
                assert_eq!(peek_last_error(), message);
            }
            if deferred {
                end_script_overlay();
                exit_deferred();
            }
            scope.with_mut(|world| {
                assert_eq!(flush_core_commands(world), StatusCode::Ok);
                assert!(world.get_component::<PointLight2D>(entity).is_none());
                assert!(world.get_component::<SpotLight2D>(entity).is_none());
                assert!(world.get_component::<DirectionalLight2D>(entity).is_none());
                assert!(world.get_component::<AmbientLight>(entity).is_none());
            });
        }
    })
    .expect("no world is bound");
}
