use super::*;

#[test]
fn light_descriptors_use_render3d_keys() {
    let mut registry = NodeComponentRegistry::new();
    register_directional_light_descriptor(&mut registry);
    register_point_light_descriptor(&mut registry);
    register_spot_light_descriptor(&mut registry);

    for key in [
        "acacia.render3d.DirectionalLight3D",
        "acacia.render3d.PointLight3D",
        "acacia.render3d.SpotLight3D",
    ] {
        let key = desc::DescriptorKey::new(key).unwrap();
        assert!(registry.get_by_descriptor_key(&key).is_some());
    }
}

#[test]
fn all_five_3d_lights_declare_layer_mask_descriptor_field_with_all_default() {
    let mut registry = NodeComponentRegistry::new();
    register_directional_light_descriptor(&mut registry);
    register_point_light_descriptor(&mut registry);
    register_spot_light_descriptor(&mut registry);
    register_rect_light_descriptor(&mut registry);
    register_disc_light_descriptor(&mut registry);

    for name in [
        "DirectionalLight3D",
        "PointLight3D",
        "SpotLight3D",
        "RectLight",
        "DiscLight",
    ] {
        let entry = registry.get_by_name(name).unwrap_or_else(|| panic!("missing {name}"));
        let field = entry
            .component_descriptor
            .fields
            .iter()
            .find(|field| field.name == "layer_mask")
            .unwrap_or_else(|| panic!("{name} descriptor missing layer_mask field"));
        assert_eq!(field.ty, desc::FieldType::U32, "{name}.layer_mask type");
        let default_fn = entry
            .default_fn
            .as_ref()
            .unwrap_or_else(|| panic!("{name} missing default_fn"));
        let default_value = default_fn().unwrap();
        assert_eq!(
            default_value
                .as_table()
                .unwrap()
                .get("layer_mask")
                .and_then(acacia_binary::Value::as_integer),
            Some(i64::from(u32::MAX)),
            "{name} default layer_mask"
        );
    }
}
