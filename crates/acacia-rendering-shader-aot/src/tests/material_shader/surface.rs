use super::*;
use acacia_render::material::MaterialShaderRender;

fn surface_source() -> String {
    shader_source().replace(
        "_padding: vec2<u32>",
        "_acacia_alpha_cutoff: f32,\n    _acacia_double_sided: u32",
    )
}

fn surface_descriptor() -> MaterialShaderDescriptor {
    let mut descriptor = descriptor();
    descriptor.render = MaterialShaderRenderDescriptor::Pbr {
        lobes: Default::default(),
    };
    descriptor
}

#[test]
fn reflects_surface_fields_and_retains_public_to_wgsl_name_mapping() {
    let mut descriptor = surface_descriptor();
    descriptor.properties[0].name = "Base colour !".into();
    descriptor.properties[0].shader_name = Some("base_color".into());
    descriptor.properties[3].name = "Albedo texture".into();
    descriptor.properties[3].shader_name = Some("albedo_texture".into());
    let compiled = compile(&descriptor, surface_source()).unwrap();
    assert_eq!(compiled.properties[0].name(), "Base colour !");
    assert_eq!(compiled.properties[0].shader_name(), "base_color");
    assert_eq!(compiled.properties[3].name(), "Albedo texture");
    assert_eq!(compiled.properties[3].shader_name(), "albedo_texture");
    let fields = compiled.render.system_uniforms().unwrap();
    assert_eq!(fields.alpha_cutoff_offset, 24);
    assert_eq!(fields.double_sided_offset, 28);
    assert!(matches!(compiled.render, MaterialShaderRender::Pbr { .. }));
    descriptor.render = MaterialShaderRenderDescriptor::Unlit;
    let unlit = compile(&descriptor, surface_source()).unwrap();
    assert_eq!(unlit.render.system_uniforms(), Some(fields));
    assert_ne!(compiled.descriptor_digest, unlit.descriptor_digest);
}

#[test]
fn rejects_missing_mistyped_and_claimed_system_fields() {
    let descriptor = surface_descriptor();
    for source in [
        shader_source(),
        surface_source().replace("_acacia_alpha_cutoff: f32", "_acacia_alpha_cutoff: u32"),
        surface_source().replace("_acacia_double_sided: u32", "_acacia_double_sided: f32"),
    ] {
        assert!(compile(&descriptor, source).unwrap_err().to_string().contains("field"));
    }
    let mut claimed = descriptor;
    claimed.properties.push(MaterialPropertyDescriptor {
        name: "Cutoff".into(),
        shader_name: Some("_acacia_alpha_cutoff".into()),
        kind: MaterialPropertyKind::Float,
        default: Some(Value::from_f32(0.0)),
        sampler: None,
        color_space: None,
    });
    assert!(
        compile(&claimed, surface_source())
            .unwrap_err()
            .to_string()
            .contains("engine-owned")
    );
}

#[test]
fn rejects_colliding_wgsl_names_and_old_descriptor_schema() {
    let mut descriptor = descriptor();
    descriptor.properties.push(MaterialPropertyDescriptor {
        name: "Different public name".into(),
        shader_name: Some("base_color".into()),
        kind: MaterialPropertyKind::Color,
        default: Some(Value::Color(acacia_core::Color::WHITE)),
        sampler: None,
        color_space: None,
    });
    assert!(
        compile(&descriptor, shader_source())
            .unwrap_err()
            .to_string()
            .contains("declared more than once")
    );
    descriptor.schema = 1;
    assert!(
        compile(&descriptor, shader_source())
            .unwrap_err()
            .to_string()
            .contains("unsupported version")
    );
}

#[test]
fn surface_compilation_distinguishes_uniform_and_field_errors() {
    use MaterialShaderCompileError as E;
    let mut desc = surface_descriptor();
    let source = surface_source()
        .replace("@group(3) @binding(0)\nvar<uniform> material: MaterialParams;", "")
        .replace("material.rim_width", "0.0")
        .replace("texel * material.base_color * f32(material.enabled)", "texel");
    assert!(matches!(compile(&desc, source), Err(E::MissingSurfaceUniform)));
    assert!(
        matches!(compile(&desc, shader_source()), Err(E::MissingSystemField { name }) if name == "_acacia_alpha_cutoff")
    );
    let wrong = surface_source().replace("_acacia_double_sided: u32", "_acacia_double_sided: f32");
    assert!(matches!(compile(&desc, wrong), Err(E::WrongSystemFieldType { name }) if name == "_acacia_double_sided"));
    desc.properties[0].shader_name = Some("_acacia_double_sided".into());
    assert!(
        matches!(compile(&desc, surface_source()), Err(E::Surface(acacia_render::material::MaterialSurfaceError::PropertyClaimsSystemField { property })) if property == desc.properties[0].name)
    );
}
