use super::*;

#[test]
fn lights_expose_shadow_contact_and_physical_source_settings() {
    let sun = DirectionalLight3D::default();
    assert!(sun.casts_shadows);
    assert!(!sun.contact_shadows);
    assert_eq!(sun.angular_diameter, 0.00925);
    assert!(sun.shadow_resolution > 0);

    let point = PointLight3D::default();
    assert!(point.casts_shadows);
    assert!(!point.contact_shadows);
    assert_eq!(point.source_radius, 0.0);
    assert!(point.shadow_resolution > 0);

    let spot = SpotLight3D::default();
    assert!(spot.casts_shadows);
    assert!(!spot.contact_shadows);
    assert_eq!(spot.source_radius, 0.0);
    assert!(spot.shadow_resolution > 0);
}

#[test]
fn directional_light_defaults() {
    let light = DirectionalLight3D::default();
    assert_eq!(light.color, Vector3::ONE);
    assert_eq!(light.intensity, 100_000.0);
}

#[test]
fn directional_light_component_name() {
    assert_eq!(DirectionalLight3D::name(), "DirectionalLight3D");
}

#[test]
fn directional_light_custom_values() {
    let light = DirectionalLight3D {
        color: Vector3::new(1.0, 0.9, 0.8),
        intensity: 2.5,
        ..Default::default()
    };
    assert_eq!(light.color, Vector3::new(1.0, 0.9, 0.8));
    assert_eq!(light.intensity, 2.5);
}

#[test]
fn directional_light_clone_eq() {
    let light = DirectionalLight3D::default();
    let cloned = light.clone();
    assert_eq!(light, cloned);
}

#[test]
fn point_light_defaults() {
    let light = PointLight3D::default();
    assert_eq!(light.color, Vector3::ONE);
    assert_eq!(light.intensity, 800.0);
    assert_eq!(light.range, 20.0);
}

#[test]
fn point_light_component_name() {
    assert_eq!(PointLight3D::name(), "PointLight3D");
}

#[test]
fn point_light_custom_values() {
    let light = PointLight3D {
        color: Vector3::new(1.0, 0.5, 0.0),
        intensity: 1600.0,
        range: 50.0,
        ..Default::default()
    };
    assert_eq!(light.color, Vector3::new(1.0, 0.5, 0.0));
    assert_eq!(light.intensity, 1600.0);
    assert_eq!(light.range, 50.0);
}

#[test]
fn point_light_clone_eq() {
    let light = PointLight3D::default();
    let cloned = light.clone();
    assert_eq!(light, cloned);
}

#[test]
fn spot_light_defaults() {
    let light = SpotLight3D::default();
    assert_eq!(light.color, Vector3::ONE);
    assert_eq!(light.intensity, 800.0);
    assert_eq!(light.range, 30.0);
    assert_eq!(light.inner_angle, 0.3491);
    assert_eq!(light.outer_angle, std::f32::consts::FRAC_PI_6);
}

#[test]
fn spot_light_component_name() {
    assert_eq!(SpotLight3D::name(), "SpotLight3D");
}

#[test]
fn spot_light_node_table_uses_spot_light_3d_and_refuses_old_key() {
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(crate::LightPlugin3D);
    let registry = app
        .world
        .remove_resource::<acacia_node::NodeComponentRegistry>()
        .unwrap();

    let node_toml = |node_id: &str, table: &str| {
        format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "SpotLight3DTest"
format_version = {format}

[[node]]
id = "{node_id}"
name = "Lamp"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.{table}]
intensity = 1200.0
range = 15.0
"#,
            format = acacia_node::NODE_FILE_FORMAT
        )
    };

    let loaded = acacia_node::load_node(
        &mut app.world,
        &registry,
        &node_toml("00000000-0000-0000-0000-000000000010", "SpotLight3D"),
    )
    .expect("node file with SpotLight3D table loads");
    {
        let light = app
            .world
            .get_component::<SpotLight3D>(loaded.root_entities[0])
            .expect("loaded entity carries SpotLight3D");
        assert_eq!(light.intensity(), 1200.0);
        assert_eq!(light.range(), 15.0);
    }

    let err = acacia_node::load_node(
        &mut app.world,
        &registry,
        &node_toml("00000000-0000-0000-0000-000000000011", "SpotLight"),
    )
    .expect_err("node file with old SpotLight table is refused");
    assert!(
        matches!(err, acacia_node::NodeError::UnknownComponent(ref name) if name == "SpotLight"),
        "expected UnknownComponent(\"SpotLight\"), got {err:?}"
    );
}

#[test]
fn spot_light_custom_values() {
    let light = SpotLight3D {
        color: Vector3::new(0.8, 0.8, 1.0),
        intensity: 400.0,
        range: 10.0,
        inner_angle: 0.2,
        outer_angle: 0.5,
        ..Default::default()
    };
    assert_eq!(light.color, Vector3::new(0.8, 0.8, 1.0));
    assert_eq!(light.intensity, 400.0);
    assert_eq!(light.range, 10.0);
    assert_eq!(light.inner_angle, 0.2);
    assert_eq!(light.outer_angle, 0.5);
}

#[test]
fn spot_light_clone_eq() {
    let light = SpotLight3D::default();
    let cloned = light.clone();
    assert_eq!(light, cloned);
}
#[test]
fn directional_light_has_an_optional_atmosphere_role() {
    assert_eq!(
        DirectionalLight3D::default().atmosphere_light,
        crate::AtmosphereLight::None
    );
    let light = DirectionalLight3D {
        atmosphere_light: crate::AtmosphereLight::Secondary,
        ..Default::default()
    };
    assert_eq!(light.atmosphere_light, crate::AtmosphereLight::Secondary);
    assert_eq!(light.angular_diameter, 0.00925);
}

#[test]
fn all_five_3d_lights_default_to_all_layers_and_round_trip_layer_mask() {
    use crate::{DiscLight, RectLight};
    let mask = RenderLayerMask::new(0b1010_0101);
    let alt = RenderLayerMask::new(0x8000_0003);

    let mut dir = DirectionalLight3D::default();
    assert_eq!(dir.layer_mask(), RenderLayerMask::ALL);
    dir.set_layer_mask(mask);
    assert_eq!(dir.layer_mask(), mask);
    assert_eq!(DirectionalLight3D::default().with_layer_mask(alt).layer_mask(), alt);

    let mut point = PointLight3D::default();
    assert_eq!(point.layer_mask(), RenderLayerMask::ALL);
    point.set_layer_mask(mask);
    assert_eq!(point.layer_mask(), mask);
    assert_eq!(PointLight3D::default().with_layer_mask(alt).layer_mask(), alt);

    let mut spot = SpotLight3D::default();
    assert_eq!(spot.layer_mask(), RenderLayerMask::ALL);
    spot.set_layer_mask(mask);
    assert_eq!(spot.layer_mask(), mask);
    assert_eq!(SpotLight3D::default().with_layer_mask(alt).layer_mask(), alt);

    let mut rect = RectLight::default();
    assert_eq!(rect.layer_mask(), RenderLayerMask::ALL);
    rect.set_layer_mask(mask);
    assert_eq!(rect.layer_mask(), mask);
    assert_eq!(RectLight::default().with_layer_mask(alt).layer_mask(), alt);

    let mut disc = DiscLight::default();
    assert_eq!(disc.layer_mask(), RenderLayerMask::ALL);
    disc.set_layer_mask(mask);
    assert_eq!(disc.layer_mask(), mask);
    assert_eq!(DiscLight::default().with_layer_mask(alt).layer_mask(), alt);

    // Omitting `layer_mask` in saved content falls back to `RenderLayerMask::ALL`.
    let parsed_dir: DirectionalLight3D = toml::from_str("intensity = 10.0\n").unwrap();
    assert_eq!(parsed_dir.layer_mask(), RenderLayerMask::ALL);
    let parsed_point: PointLight3D = toml::from_str("range = 5.0\n").unwrap();
    assert_eq!(parsed_point.layer_mask(), RenderLayerMask::ALL);
    let parsed_spot: SpotLight3D = toml::from_str("range = 5.0\n").unwrap();
    assert_eq!(parsed_spot.layer_mask(), RenderLayerMask::ALL);
    let parsed_rect: RectLight = toml::from_str("intensity = 10.0\n").unwrap();
    assert_eq!(parsed_rect.layer_mask(), RenderLayerMask::ALL);
    let parsed_disc: DiscLight = toml::from_str("intensity = 10.0\n").unwrap();
    assert_eq!(parsed_disc.layer_mask(), RenderLayerMask::ALL);

    // Explicit `layer_mask` round-trips through TOML serialization.
    let saved = toml::to_string(&PointLight3D::default().with_layer_mask(mask)).unwrap();
    let loaded: PointLight3D = toml::from_str(&saved).unwrap();
    assert_eq!(loaded.layer_mask(), mask);
}

#[test]
fn directional_light_angular_diameter_defaults_and_bounds_are_in_radians() {
    let mut light = DirectionalLight3D::default();
    assert_eq!(light.angular_diameter(), 0.00925);
    assert_eq!(
        light.set_angular_diameter(std::f32::consts::PI + 0.01),
        Err(Light3DError::AngularDiameterOutOfRange)
    );
    assert_eq!(light.angular_diameter(), 0.00925);
}

#[test]
fn all_five_3d_lights_default_and_round_trip_temperature_volumetric_and_shadow_bias() {
    use crate::{DiscLight, RectLight, ShadowBias};

    let bias = ShadowBias {
        depth: 0.01,
        slope: 2.25,
        normal: 0.05,
        ..Default::default()
    };
    let default_bias = ShadowBias::default();
    assert_eq!(default_bias.depth, 0.005);
    assert_eq!(default_bias.slope, 1.5);
    assert_eq!(default_bias.normal, 0.02);

    macro_rules! check_light_base {
        ($light:ty) => {{
            let mut light = <$light>::default();
            assert!(!light.use_color_temperature());
            assert_eq!(light.color_temperature(), 6500.0);
            assert_eq!(light.shadow_bias(), None);

            light.set_use_color_temperature(true);
            light.set_color_temperature(3200.0).unwrap();
            light.set_shadow_bias(Some(bias)).unwrap();
            assert!(light.use_color_temperature());
            assert_eq!(light.color_temperature(), 3200.0);
            assert_eq!(light.shadow_bias(), Some(bias));

            let built = <$light>::default()
                .with_use_color_temperature(true)
                .with_color_temperature(3200.0)
                .unwrap()
                .with_shadow_bias(Some(bias))
                .unwrap();
            assert_eq!(built, light);

            // Serializing with shadow_bias = None omits the shadow_bias table.
            let default_saved = toml::to_string(&<$light>::default()).unwrap();
            assert!(!default_saved.contains("shadow_bias"), "{default_saved}");
            let parsed_empty: $light = toml::from_str("").unwrap();
            assert_eq!(parsed_empty, <$light>::default());

            // Serializing with explicit values round-trips all fields including shadow_bias.
            let saved = toml::to_string(&light).unwrap();
            assert!(saved.contains("shadow_bias"), "{saved}");
            let loaded: $light = toml::from_str(&saved).unwrap();
            assert_eq!(loaded, light);

            // Clearing shadow_bias returns to None.
            light.set_shadow_bias(None).unwrap();
            assert_eq!(light.shadow_bias(), None);
        }};
    }

    macro_rules! check_punctual_volumetric {
        ($light:ty) => {{
            let mut light = <$light>::default();
            assert_eq!(light.volumetric_intensity(), 1.0);
            light.set_volumetric_intensity(2.5).unwrap();
            assert_eq!(light.volumetric_intensity(), 2.5);
            let built = <$light>::default().with_volumetric_intensity(2.5).unwrap();
            assert_eq!(built, light);
            let saved = toml::to_string(&light).unwrap();
            let loaded: $light = toml::from_str(&saved).unwrap();
            assert_eq!(loaded.volumetric_intensity(), 2.5);
        }};
    }

    check_light_base!(DirectionalLight3D);
    check_light_base!(PointLight3D);
    check_light_base!(SpotLight3D);
    check_light_base!(RectLight);
    check_light_base!(DiscLight);
    check_punctual_volumetric!(DirectionalLight3D);
    check_punctual_volumetric!(PointLight3D);
    check_punctual_volumetric!(SpotLight3D);
    assert!(
        !toml::to_string(&RectLight::default())
            .unwrap()
            .contains("volumetric_intensity")
    );
    assert!(
        !toml::to_string(&DiscLight::default())
            .unwrap()
            .contains("volumetric_intensity")
    );
}

#[test]
fn all_five_3d_lights_default_to_mixed_bake_mode_and_round_trip() {
    use crate::{DiscLight, RectLight};

    assert_eq!(LightBakeMode::default(), LightBakeMode::Mixed);

    macro_rules! check_bake_mode {
        ($light:ty) => {{
            let default_light = <$light>::default();
            assert_eq!(default_light.bake_mode(), LightBakeMode::Mixed);
            let parsed_missing: $light = toml::from_str("").unwrap();
            assert_eq!(parsed_missing.bake_mode(), LightBakeMode::Mixed);

            for (mode, expected) in [
                (LightBakeMode::Realtime, "Realtime"),
                (LightBakeMode::Mixed, "Mixed"),
                (LightBakeMode::Baked, "Baked"),
            ] {
                let built = <$light>::default().with_bake_mode(mode);
                assert_eq!(built.bake_mode(), mode);
                let saved = toml::to_string(&built).unwrap();
                assert!(
                    saved.contains(&format!("bake_mode = \"{expected}\"")),
                    "expected bake_mode = \"{expected}\" in:\n{saved}"
                );
                let loaded: $light = toml::from_str(&saved).unwrap();
                assert_eq!(loaded.bake_mode(), mode);
            }
        }};
    }

    check_bake_mode!(DirectionalLight3D);
    check_bake_mode!(PointLight3D);
    check_bake_mode!(SpotLight3D);
    check_bake_mode!(RectLight);
    check_bake_mode!(DiscLight);
}
