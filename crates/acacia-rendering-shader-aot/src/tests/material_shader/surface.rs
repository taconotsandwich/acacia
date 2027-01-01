use super::*;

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
    descriptor.properties.pop();
    descriptor.schema = 1;
    assert!(
        compile(&descriptor, shader_source())
            .unwrap_err()
            .to_string()
            .contains("unsupported version")
    );
}

#[test]
fn an_authored_material_needs_a_shader_source() {
    assert!(matches!(
        compile(&surface_descriptor(), shader_source()),
        Err(MaterialShaderCompileError::SurfaceShaderRequired)
    ));
}
