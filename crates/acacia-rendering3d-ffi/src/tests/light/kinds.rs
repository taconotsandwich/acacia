use super::*;

#[test]
fn each_kind_reads_and_writes_only_its_own_component() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, PointLight3D::default().with_intensity(800.0).unwrap());
    world.add_component(entity, SpotLight3D::default().with_intensity(400.0).unwrap());
    enter_world(&mut world, |scope| {
        let mut spot_data = spot(entity.into());
        assert_eq!(spot_data.intensity, 400.0);
        assert_eq!(point(entity.into()).intensity, 800.0);
        spot_data.intensity = 123.0;
        assert_eq!(acacia_spot_light3d_set(entity.into(), Some(&spot_data)), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<SpotLight3D>(entity).unwrap().intensity(), 123.0);
            assert_eq!(world.get_component::<PointLight3D>(entity).unwrap().intensity(), 800.0);
        });
        let mut out = encode_directional(&DirectionalLight3D::default());
        assert_eq!(
            acacia_directional_light3d_get(entity.into(), Out::from(&mut out)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(peek_last_error(), "entity has no DirectionalLight3D component");
    })
    .expect("no world is bound");
}

/// Every light set leaves an entity without the kind as it was, both in an
/// immediate call and in a deferred one that is flushed.
#[test]
fn a_light_set_without_the_kind_fails_and_adds_nothing() {
    let mut world = setup_world();
    let entity = world.spawn();
    let directional_data = encode_directional(&DirectionalLight3D::default());
    let point_data = encode_point(&PointLight3D::default());
    let spot_data = encode_spot(&SpotLight3D::default());
    let rect_data = encode_rect(&RectLight::default());
    let disc_data = encode_disc(&DiscLight::default());
    enter_world(&mut world, |scope| {
        for deferred in [false, true] {
            if deferred {
                enter_deferred();
                begin_script_overlay();
            }
            let sets: [(&dyn Fn() -> StatusCode, &str); 5] = [
                (
                    &|| acacia_directional_light3d_set(entity.into(), Some(&directional_data)),
                    "entity has no DirectionalLight3D component",
                ),
                (
                    &|| acacia_point_light3d_set(entity.into(), Some(&point_data)),
                    "entity has no PointLight3D component",
                ),
                (
                    &|| acacia_spot_light3d_set(entity.into(), Some(&spot_data)),
                    "entity has no SpotLight3D component",
                ),
                (
                    &|| acacia_rect_light_set(entity.into(), Some(&rect_data)),
                    "entity has no RectLight component",
                ),
                (
                    &|| acacia_disc_light_set(entity.into(), Some(&disc_data)),
                    "entity has no DiscLight component",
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
                assert!(world.get_component::<DirectionalLight3D>(entity).is_none());
                assert!(world.get_component::<PointLight3D>(entity).is_none());
                assert!(world.get_component::<SpotLight3D>(entity).is_none());
                assert!(world.get_component::<RectLight>(entity).is_none());
                assert!(world.get_component::<DiscLight>(entity).is_none());
            });
        }
    })
    .expect("no world is bound");
}
