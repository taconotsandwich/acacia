use super::*;
use crate::compile_material_shader_descriptor;
use acacia_material::{
    MaterialBlendMode, MaterialCullMode, MaterialPassPhase, MaterialPropertyDescriptor, MaterialPropertyKind,
    MaterialShaderDescriptor,
};
use acacia_value::Value;
use std::collections::BTreeMap;

const SHADER_ID: &str = "22222222-2222-2222-2222-222222222222";

fn shader_source() -> String {
    format!(
        r#"#import "{}"

struct MaterialParams {{
    base_color: vec4<f32>,
    rim_width: f32,
    enabled: u32,
    _padding: vec2<u32>,
}};

@group(3) @binding(0)
var<uniform> material: MaterialParams;
@group(3) @binding(1)
var albedo_texture: texture_2d<f32>;
@group(3) @binding(2)
var main_sampler: sampler;

@vertex
fn vs_surface(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    return acacia_surface_vertex(input, instance_index);
}}

@vertex
fn vs_outline(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    let position = input.position + input.normal * material.rim_width;
    return acacia_surface_vertex_at(input, instance_index, position, input.normal);
}}

@fragment
fn fs_surface(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    let texel = textureSample(albedo_texture, main_sampler, input.uv);
    return texel * material.base_color * f32(material.enabled);
}}
"#,
        acacia_shader_aot::SURFACE_SHADER_IMPORT
    )
}

fn descriptor() -> MaterialShaderDescriptor {
    serde_json::from_value(serde_json::json!({
        "schema": 2,
        "shader": SHADER_ID,
        "properties": [
            {
                "kind": "color",
                "name": "base_color",
                "default": {"color": {"r": 1.0, "g": 0.5, "b": 0.25, "a": 1.0}}
            },
            { "kind": "float", "name": "rim_width", "default": {"float": 0.02} },
            { "kind": "bool", "name": "enabled", "default": {"bool": true} },
            {
                "kind": "texture",
                "name": "albedo_texture",
                "sampler": "main_sampler",
                "color_space": "srgb",
                "default": {"asset": "00000000-0000-0000-0000-000000000000"}
            }
        ],
        "samplers": [{ "name": "main_sampler", "state": {} }],
        "passes": [
            {
                "name": "outline",
                "vertex_entry": "vs_outline",
                "fragment_entry": "fs_surface",
                "cull": "front"
            },
            {
                "name": "surface",
                "vertex_entry": "vs_surface",
                "fragment_entry": "fs_surface"
            }
        ]
    }))
    .unwrap()
}

fn compile(descriptor: &MaterialShaderDescriptor, source: String) -> Result<acacia_material::MaterialShader, String> {
    compile_material_shader_descriptor(
        descriptor,
        &ProjectShaderSource {
            library_key: format!("project://{}", descriptor.shader.id()),
            virtual_path: "assets/shaders/material.wgsl".to_string(),
            source,
        },
        &BTreeMap::new(),
    )
}

#[test]
fn compiler_bakes_uniform_offsets_bindings_and_ordered_passes() {
    let compiled = compile(&descriptor(), shader_source()).unwrap();

    assert_eq!(compiled.uniform_size, 32);
    assert_eq!(
        compiled.uniform_visibility,
        acacia_rhi::ShaderStages::VERTEX | acacia_rhi::ShaderStages::FRAGMENT
    );
    assert_eq!(compiled.properties[0].kind, MaterialPropertyKind::Color);
    assert_eq!(compiled.properties[0].offset, 0);
    assert_eq!(compiled.properties[1].kind, MaterialPropertyKind::Float);
    assert_eq!(compiled.properties[1].offset, 16);
    assert_eq!(compiled.properties[2].kind, MaterialPropertyKind::Bool);
    assert_eq!(compiled.properties[2].offset, 20);
    assert_eq!(compiled.properties[3].kind, MaterialPropertyKind::Texture);
    let texture = compiled.properties[3].texture.unwrap();
    assert_eq!(texture.binding, 1);
    assert_eq!(texture.sampler_binding, 2);
    assert_eq!(texture.visibility, acacia_rhi::ShaderStages::FRAGMENT);
    assert_eq!(compiled.samplers[0].binding, 2);
    assert_eq!(compiled.samplers[0].visibility, acacia_rhi::ShaderStages::FRAGMENT);
    assert_eq!(
        compiled
            .passes
            .iter()
            .map(|pass| pass.name.as_str())
            .collect::<Vec<_>>(),
        ["outline", "surface"]
    );
    assert_eq!(compiled.passes[0].cull, MaterialCullMode::Front);
    assert!(compiled.passes.iter().all(|pass| pass.depth_write));
    assert_ne!(compiled.abi_digest, [0; 32]);
    assert_ne!(compiled.interface_digest, [0; 32]);
    assert_ne!(compiled.descriptor_digest, [0; 32]);
}

#[test]
fn descriptor_digest_covers_pass_state_and_shader_interface() {
    let base = descriptor();
    let compiled = compile(&base, shader_source()).unwrap();

    let mut changed_pass = base.clone();
    changed_pass.passes[0].cull = MaterialCullMode::Back;
    let changed_pass = compile(&changed_pass, shader_source()).unwrap();
    assert_ne!(compiled.descriptor_digest, changed_pass.descriptor_digest);

    let changed_source = shader_source().replace("material.rim_width;", "material.rim_width * 1.0;");
    let changed_source = compile(&base, changed_source).unwrap();
    assert_ne!(compiled.interface_digest, changed_source.interface_digest);
    assert_ne!(compiled.descriptor_digest, changed_source.descriptor_digest);
}

#[test]
fn compiler_rejects_invalid_property_binding_and_pass_contracts() {
    let mut wrong_type = descriptor();
    wrong_type.properties[0] = MaterialPropertyDescriptor {
        name: "base_color".to_string(),
        kind: MaterialPropertyKind::Float,
        default: Some(Value::from_f32(1.0)),
        sampler: None,
        color_space: None,
    };
    let error = compile(&wrong_type, shader_source()).unwrap_err();
    assert!(error.contains("does not match its WGSL uniform field type"), "{error}");

    let forbidden_binding = format!(
        "{}\n@group(0) @binding(1) var<uniform> forbidden: vec4<f32>;\n",
        shader_source()
    );
    let error = compile(&descriptor(), forbidden_binding).unwrap_err();
    assert!(error.contains("outside the project material group"), "{error}");

    let mut invalid_pass = descriptor();
    invalid_pass.passes[0].phase = MaterialPassPhase::Transparent;
    invalid_pass.passes[0].blend = MaterialBlendMode::Opaque;
    let error = compile(&invalid_pass, shader_source()).unwrap_err();
    assert!(error.contains("must select a blend mode"), "{error}");
}

#[test]
fn compiler_rejects_material_resources_unused_by_declared_passes() {
    let source = shader_source().replace(
        "let texel = textureSample(albedo_texture, main_sampler, input.uv);",
        "let texel = vec4<f32>(1.0);",
    );
    let error = compile(&descriptor(), source).unwrap_err();
    assert!(
        error.contains("material texture 'albedo_texture' is not used"),
        "{error}"
    );
}

#[test]
fn compiler_rejects_undescribed_material_resources() {
    let source = format!(
        "{}\n@group(3) @binding(3) var extra_texture: texture_2d<f32>;\n",
        shader_source()
    );
    let error = compile(&descriptor(), source).unwrap_err();
    assert!(error.contains("has no property or sampler descriptor"), "{error}");
}
