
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
