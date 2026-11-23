use super::*;
use crate::graph_compiler::ir::{GraphIR, MasterType, PropertyIR};

fn graph_with(props: Vec<(&str, PortType)>) -> GraphIR {
    GraphIR {
        name: "t".into(),
        master_type: MasterType::Pbr,
        nodes: vec![],
        edges: vec![],
        properties: props
            .into_iter()
            .map(|(n, ty)| PropertyIR {
                name: n.to_string(),
                port_type: ty,
                default_value: None,
                texture_color_space: Default::default(),
            })
            .collect(),
    }
}

#[test]
fn packs_mixed_types_with_std140_offsets() {
    use PortType::*;
    let layout = compute_layout(&graph_with(vec![
        ("Roughness", Float),
        ("Tiling", Vec2),
        ("Shallow", Color),
    ]));
    // Float at 0, Vec2 aligns to 8, Color (vec4) aligns to 16.
    assert_eq!(layout.uniforms[0].offset, 0);
    assert_eq!(layout.uniforms[1].offset, 8);
    assert_eq!(layout.uniforms[2].offset, 16);
    assert_eq!(layout.alpha_cutoff_offset, 32);
    assert_eq!(layout.uniform_size, 48);
}

#[test]
fn vec3_then_scalar_fills_the_tail() {
    use PortType::*;
    let layout = compute_layout(&graph_with(vec![("N", Vec3), ("S", Float)]));
    assert_eq!(layout.uniforms[0].offset, 0);
    assert_eq!(layout.uniforms[1].offset, 12);
    assert_eq!(layout.alpha_cutoff_offset, 16);
    assert_eq!(layout.uniform_size, 32);
}

#[test]
fn textures_get_binding_pairs() {
    use PortType::*;
    let layout = compute_layout(&graph_with(vec![("Albedo", Texture2D), ("Normal", Texture2D)]));
    assert_eq!(layout.textures[0].texture_binding, 1);
    assert_eq!(layout.textures[0].sampler_binding, 2);
    assert_eq!(layout.textures[1].texture_binding, 3);
    assert_eq!(layout.textures[1].sampler_binding, 4);
    assert_eq!(layout.alpha_cutoff_offset, 0);
    assert_eq!(layout.uniform_size, 16);
    assert_eq!(layout.uniform_defaults, vec![0; 16]);
}

#[test]
fn duplicate_sanitized_names_are_disambiguated() {
    use PortType::*;
    let layout = compute_layout(&graph_with(vec![("a b", Float), ("a_b", Float)]));
    assert_ne!(layout.uniforms[0].wgsl_name, layout.uniforms[1].wgsl_name);
}

#[test]
fn authored_cutoff_property_does_not_shadow_the_engine_field() {
    let layout = compute_layout(&graph_with(vec![("alpha_cutoff", PortType::Float)]));
    assert_eq!(layout.uniforms[0].name, "alpha_cutoff");
    assert_eq!(layout.uniforms[0].wgsl_name, "alpha_cutoff_1");
    assert_eq!(layout.uniforms[0].offset, 0);
    assert_eq!(layout.alpha_cutoff_offset, 4);
}

#[test]
fn packs_uniform_defaults_and_carries_texture_default() {
    use PortType::*;

    let texture = acacia_core::AssetId::new();
    let mut graph = graph_with(vec![("Roughness", Float), ("Albedo", Texture2D)]);
    graph.properties[0].default_value = Some(PropertyDefault::Float(0.65));
    graph.properties[1].default_value = Some(PropertyDefault::Texture2D(texture));

    let layout = compute_layout(&graph);
    assert_eq!(&layout.uniform_defaults[..4], &0.65f32.to_le_bytes());
    assert_eq!(layout.uniform_defaults.len(), layout.uniform_size as usize);
    assert_eq!(layout.textures[0].default_asset, Some(texture));
}
