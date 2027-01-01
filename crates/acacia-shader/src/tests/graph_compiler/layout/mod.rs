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
                texture_wrap_mode: Default::default(),
            })
            .collect(),
    }
}

#[test]
fn uniforms_keep_the_declared_order_and_types() {
    use PortType::*;
    let layout = compute_layout(&graph_with(vec![
        ("Roughness", Float),
        ("Tiling", Vec2),
        ("Shallow", Color),
        ("N", Vec3),
    ]));
    let fields: Vec<_> = layout
        .uniforms
        .iter()
        .map(|field| (field.name.as_str(), field.wgsl_name.as_str(), field.ty))
        .collect();
    assert_eq!(
        fields,
        [
            ("Roughness", "Roughness", Float),
            ("Tiling", "Tiling", Vec2),
            ("Shallow", "Shallow", Color),
            ("N", "N", Vec3),
        ]
    );
}

#[test]
fn a_texture_is_bound_with_its_own_sampler() {
    use PortType::*;
    let layout = compute_layout(&graph_with(vec![("Albedo", Texture2D), ("Normal", Texture2D)]));
    let inputs = layout.inputs().unwrap();
    assert_eq!(inputs.texture_binding("Albedo_texture"), Some(1));
    assert_eq!(inputs.texture_binding("Normal_texture"), Some(2));
    assert_eq!(inputs.sampler_binding("Albedo_sampler"), Some(3));
    assert_eq!(inputs.sampler_binding("Normal_sampler"), Some(4));
    assert!(layout.uniforms.is_empty());
}

#[test]
fn every_property_name_becomes_an_input_name() {
    use PortType::*;
    let names = [
        "fn",
        "sampler2D",
        "material",
        "AcaciaMaterial",
        "a -- b",
        "  ",
        "é",
        "gl_Position",
        "_",
        "9",
    ];
    let uniforms = names.map(|name| (name, Float));
    let textures = names.map(|name| (name, Texture2D));
    for properties in [uniforms, textures] {
        let layout = compute_layout(&graph_with(properties.into()));
        layout.inputs().unwrap_or_else(|error| panic!("{error}"));
    }
}

#[test]
fn duplicate_sanitized_names_are_disambiguated() {
    use PortType::*;
    let layout = compute_layout(&graph_with(vec![("a b", Float), ("a_b", Float)]));
    assert_ne!(layout.uniforms[0].wgsl_name, layout.uniforms[1].wgsl_name);
}

#[test]
fn identifiers_are_sanitized_before_they_are_disambiguated() {
    use PortType::*;
    let layout = compute_layout(&graph_with(vec![("2-D Tint", Float), ("2 D Tint", Float)]));
    assert_eq!(layout.uniforms[0].wgsl_name, "_2_D_Tint");
    assert_eq!(layout.uniforms[1].wgsl_name, "_2_D_Tint_1");
}

#[test]
fn a_texture_global_does_not_take_a_uniform_member_name() {
    use PortType::*;
    let layout = compute_layout(&graph_with(vec![("a_texture", Float), ("a", Texture2D)]));
    assert_eq!(layout.uniforms[0].wgsl_name, "a_texture");
    assert_eq!(layout.textures[0].wgsl_name, "a_1");
}

#[test]
fn authored_engine_names_do_not_claim_the_engine_members() {
    let layout = compute_layout(&graph_with(vec![
        ("_acacia_alpha_cutoff", PortType::Float),
        ("_acacia_double_sided", PortType::Float),
    ]));
    assert_eq!(layout.uniforms[0].name, "_acacia_alpha_cutoff");
    assert_eq!(layout.uniforms[0].wgsl_name, "p_acacia_alpha_cutoff");
    assert_eq!(layout.uniforms[1].wgsl_name, "p_acacia_double_sided");
}

#[test]
fn carries_typed_uniform_and_texture_defaults() {
    use PortType::*;

    let texture = acacia_core::AssetId::new();
    let mut graph = graph_with(vec![("Roughness", Float), ("Albedo", Texture2D)]);
    graph.properties[0].default_value = Some(PropertyDefault::Float(0.65));
    graph.properties[1].default_value = Some(PropertyDefault::Texture2D(texture));

    let layout = compute_layout(&graph);
    assert_eq!(layout.uniforms[0].default, Some(PropertyDefault::Float(0.65)));
    assert_eq!(layout.textures[0].default_asset, Some(texture));
}
