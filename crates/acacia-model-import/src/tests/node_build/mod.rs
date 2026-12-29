#[cfg(feature = "lights")]
use std::f32::consts::PI;

use acacia_api_desc::{DescriptorKey, FieldId};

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
    registry.register_runtime::<()>("SkinnedMeshRenderer");
    let descriptor = registry
        .get_by_name("SkinnedMeshRenderer")
        .expect("registered skinned mesh renderer");

    assert!(components.contains_key(&acacia_node::file::component_storage_key(descriptor.descriptor.id)));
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

fn imported_light_fields(light: ModelLight, component_key: &str) -> ([f64; 3], f64) {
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
    let field = |name| fields.get(&FieldId::from_component_field(&key, name).to_string());

    let color: Vec<f64> = field("color")
        .and_then(acacia_binary::Value::as_array)
        .expect("light color")
        .iter()
        .map(|channel| channel.as_float().expect("light color channel"))
        .collect();
    let intensity = field("intensity")
        .and_then(acacia_binary::Value::as_float)
        .expect("light intensity");
    (color.try_into().expect("three color channels"), intensity)
}

fn imported_light_intensity(light: ModelLight, component_key: &str) -> f64 {
    imported_light_fields(light, component_key).1
}

/// A light of every kind with `color` and an intensity of 100 in its
/// format's unit, with the key of the component it imports as.
#[cfg(feature = "lights")]
fn lights_with_color(color: [f32; 3]) -> [(ModelLight, &'static str); 3] {
    let intensity = 100.0;
    [
        (
            ModelLight::Directional { color, intensity },
            "acacia.render3d.DirectionalLight3D",
        ),
        (
            ModelLight::Point {
                color,
                intensity,
                range: 10.0,
            },
            "acacia.render3d.PointLight3D",
        ),
        (
            ModelLight::Spot {
                color,
                intensity,
                range: 10.0,
                inner_angle: 15.0_f32.to_radians(),
                outer_angle: 30.0_f32.to_radians(),
            },
            "acacia.render3d.SpotLight3D",
        ),
    ]
}

#[cfg(feature = "lights")]
#[test]
fn a_linear_light_color_imports_as_srgb() {
    let white = lights_with_color([1.0; 3]);
    for ((light, key), (white, _)) in lights_with_color([1.0, 0.5, 0.25]).into_iter().zip(white) {
        let (color, intensity) = imported_light_fields(light, key);
        // 0.5 and 0.25 of linear light, encoded to sRGB.
        for (channel, expected) in color.into_iter().zip([1.0, 0.735_356_98, 0.537_098_73]) {
            assert!((channel - expected).abs() < 1e-6, "{key}: {color:?}");
        }
        let (white, white_intensity) = imported_light_fields(white, key);
        assert_eq!(white, [1.0; 3], "{key}: white stays white");
        assert_eq!(intensity, white_intensity, "{key}: a tint takes no power");
    }
}

/// A light's color holds channels up to 1.
#[cfg(feature = "lights")]
#[test]
fn a_light_color_above_one_imports_its_excess_as_intensity() {
    let tinted = lights_with_color([1.0, 0.5, 0.25]);
    for ((bright, key), (tinted, _)) in lights_with_color([4.0, 2.0, 1.0]).into_iter().zip(tinted) {
        let (color, intensity) = imported_light_fields(bright, key);
        let (expected_color, expected_intensity) = imported_light_fields(tinted, key);
        assert_eq!(color, expected_color, "{key}");
        let ratio = intensity / expected_intensity;
        assert!((ratio - 4.0).abs() < 1e-6, "{key}: {ratio} times the light");
    }
}

#[cfg(feature = "lights")]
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

#[cfg(feature = "lights")]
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

/// A field the light descriptor does not declare fails the node file's load,
/// so an imported light may write only the fields its descriptor lists.
#[cfg(feature = "lights")]
#[test]
fn imported_lights_write_only_fields_their_descriptors_declare() {
    let mut registry = acacia_node::NodeComponentRegistry::new();
    acacia_light3d::register_directional_light_descriptor(&mut registry);
    acacia_light3d::register_point_light_descriptor(&mut registry);
    acacia_light3d::register_spot_light_descriptor(&mut registry);
    let lights = [
        (
            ModelLight::Directional {
                color: [1.0; 3],
                intensity: 1.0,
            },
            "DirectionalLight3D",
        ),
        (
            ModelLight::Point {
                color: [1.0; 3],
                intensity: 1.0,
                range: 10.0,
            },
            "PointLight3D",
        ),
        (
            ModelLight::Spot {
                color: [1.0; 3],
                intensity: 1.0,
                range: 10.0,
                inner_angle: 15.0_f32.to_radians(),
                outer_angle: 30.0_f32.to_radians(),
            },
            "SpotLight3D",
        ),
    ];

    for (light, name) in lights {
        let mut components = acacia_binary::Table::new();
        add_light_component(&mut components, &light).expect("light component");
        let descriptor = registry.get_by_name(name).expect("registered light");
        let fields = components
            .get(&acacia_node::file::component_storage_key(descriptor.descriptor.id))
            .and_then(|payload| payload.get(acacia_node::file::COMPONENT_FIELDS_FIELD))
            .expect("light fields");

        acacia_node::file::decode_component_fields(&descriptor.component_descriptor, fields)
            .unwrap_or_else(|err| panic!("{name}: {err}"));
    }
}

#[test]
fn default_morph_weights_keeps_finite_non_zero_targets() {
    let doc = ModelDocument {
        meshes: vec![crate::document::ModelMesh {
            morph_targets: vec![0, 1],
            ..Default::default()
        }],
        morphs: vec![
            crate::document::ModelMorph {
                name: "Blink".to_string(),
                default_weight: 0.5,
                ..Default::default()
            },
            crate::document::ModelMorph {
                name: "Neutral".to_string(),
                default_weight: 0.0,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    assert_eq!(default_morph_weights(&doc, 0), vec![("Blink".to_string(), 0.5)]);
}
