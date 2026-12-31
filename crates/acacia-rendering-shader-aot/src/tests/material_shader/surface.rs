use super::*;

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
    let desc = surface_descriptor();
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
}

#[test]
fn an_authored_material_needs_a_surface_source() {
    assert!(matches!(
        compile(&surface_descriptor(), surface_source()),
        Err(MaterialShaderCompileError::SurfaceShaderRequired)
    ));
}
