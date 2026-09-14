use std::f32::consts::PI;

use super::*;

mod names;

#[test]
fn skinned_mesh_import_uses_registered_renderer_key() {
    let mut components = acacia_binary::Table::new();
    add_skin_animation_components(
        &mut components,
        AssetId::new(),
        AnimationNodeBinding {
            skeleton_id: AssetId::new(),
            bone_count: 1,
        },
    )
    .expect("skin components");

    let mut registry = acacia_node::NodeComponentRegistry::new();
    registry.register_runtime::<()>("SkinnedMeshRenderer3D");
    let descriptor = registry
        .get_by_name("SkinnedMeshRenderer3D")
        .expect("registered skinned mesh renderer");

    assert!(
        components.contains_key(&acacia_node::file::component_storage_key(
            descriptor.descriptor.id
        ))
    );
}

#[test]
fn imported_animator_does_not_auto_assign_generated_graph() {
    let mut components = acacia_binary::Table::new();
    add_animation_controller_components(
        &mut components,
        AnimationNodeBinding {
            skeleton_id: AssetId::new(),
            bone_count: 1,
        },
    )
    .expect("animation controller components");

    let key = DescriptorKey::new("acacia.animation.Animator3D").expect("animator key");
    let payload = components
        .get(&key.descriptor_id().to_string())
        .expect("animator payload");
    let fields = payload
        .get(acacia_node::file::COMPONENT_FIELDS_FIELD)
        .and_then(acacia_binary::Value::as_table)
        .expect("animator fields");
    let graph = FieldId::from_component_field(&key, "Graph").to_string();

    assert_eq!(
        fields.get(&graph),
        Some(&acacia_binary::Value::String(AssetId::NIL.to_string()))
    );
}

fn imported_light_intensity(light: ModelLight, component_key: &str) -> f64 {
    let mut components = acacia_binary::Table::new();
    add_light_component(&mut components, &light).expect("light component");

    let key = DescriptorKey::new(component_key).expect("component key");
    let payload = components
        .get(&key.descriptor_id().to_string())
        .expect("component payload");
    let fields = payload
        .get(acacia_node::file::COMPONENT_FIELDS_FIELD)
        .and_then(acacia_binary::Value::as_table)
        .expect("component fields");
    let intensity = FieldId::from_component_field(&key, "intensity").to_string();

    fields
        .get(&intensity)
        .and_then(acacia_binary::Value::as_float)
        .expect("light intensity")
}

#[test]
fn point_light_imports_candela_as_lumens() {
    let intensity_cd = 100.0_f32;
    let imported = imported_light_intensity(
        ModelLight::Point {
            color: [1.0; 3],
            intensity: intensity_cd,
            range: 10.0,
        },
        "acacia.render3d.PointLight3D",
    );
    let expected_lm = intensity_cd * 4.0 * PI;

    assert_eq!(imported, expected_lm as f64);
    assert_ne!(imported, intensity_cd as f64);
}

#[test]
fn spot_light_imports_less_power_than_point_light_at_same_intensity() {
    let intensity_cd = 100.0_f32;
    let outer_angle = 30.0_f32.to_radians();
    let spot = imported_light_intensity(
        ModelLight::Spot {
            color: [1.0; 3],
            intensity: intensity_cd,
            range: 10.0,
            inner_angle: 15.0_f32.to_radians(),
            outer_angle,
        },
        "acacia.render3d.SpotLight3D",
    );
    let point = imported_light_intensity(
        ModelLight::Point {
            color: [1.0; 3],
            intensity: intensity_cd,
            range: 10.0,
        },
        "acacia.render3d.PointLight3D",
    );

    assert!(spot < point);
}

#[test]
fn directional_light_import_preserves_intensity() {
    let intensity = 42.5_f32;
    let imported = imported_light_intensity(
        ModelLight::Directional {
            color: [1.0; 3],
            intensity,
        },
        "acacia.render3d.DirectionalLight3D",
    );

    assert_eq!(imported, intensity as f64);
}
