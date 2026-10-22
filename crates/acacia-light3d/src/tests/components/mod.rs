use super::*;

#[test]
fn lights_expose_shadow_contact_and_physical_source_settings() {
    let sun = DirectionalLight3D::default();
    assert!(sun.casts_shadows);
    assert!(!sun.contact_shadows);
    assert_eq!(sun.angular_diameter, 0.53);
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
    assert_eq!(light.color, Vec3::ONE);
    assert_eq!(light.intensity, 100_000.0);
}

#[test]
fn directional_light_component_name() {
    assert_eq!(DirectionalLight3D::name(), "DirectionalLight3D");
}

#[test]
fn directional_light_custom_values() {
    let light = DirectionalLight3D {
        color: Vec3::new(1.0, 0.9, 0.8),
        intensity: 2.5,
        ..Default::default()
    };
    assert_eq!(light.color, Vec3::new(1.0, 0.9, 0.8));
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
    assert_eq!(light.color, Vec3::ONE);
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
        color: Vec3::new(1.0, 0.5, 0.0),
        intensity: 1600.0,
        range: 50.0,
        ..Default::default()
    };
    assert_eq!(light.color, Vec3::new(1.0, 0.5, 0.0));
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
    assert_eq!(light.color, Vec3::ONE);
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
fn spot_light_custom_values() {
    let light = SpotLight3D {
        color: Vec3::new(0.8, 0.8, 1.0),
        intensity: 400.0,
        range: 10.0,
        inner_angle: 0.2,
        outer_angle: 0.5,
        ..Default::default()
    };
    assert_eq!(light.color, Vec3::new(0.8, 0.8, 1.0));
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
    assert_eq!(light.angular_diameter, 0.53);
}
