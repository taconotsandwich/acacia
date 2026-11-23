use std::collections::BTreeMap;

use acacia_material::{shader_registry::surface_shader_contract, surface_variants::SurfaceShaderKind};
use acacia_render::material::{
    MATERIAL_SHADER_SCHEMA, MaterialPropertyDescriptor, MaterialPropertyKind, MaterialShader, MaterialShaderDescriptor,
    MaterialShaderRender, MaterialShaderRenderDescriptor,
};
use acacia_rendering_shader_aot::{MaterialShaderCompileError, compile_material_shader_descriptor};
use acacia_shader_aot::ProjectShaderSource;
use acacia_value::Value;

fn provider_source(unlit: bool) -> String {
    let bindings = r#"
struct SurfaceMaterialParams {
    base_color: vec4<f32>,
    rim_width: f32,
    enabled: u32,
    _acacia_alpha_cutoff: f32,
    _acacia_double_sided: u32,
};
@group(3) @binding(0) var<uniform> material: SurfaceMaterialParams;
@group(3) @binding(1) var albedo_texture: texture_2d<f32>;
@group(3) @binding(2) var main_sampler: sampler;
"#;
    let color = "textureSample(albedo_texture, main_sampler, input.uv) * material.base_color * f32(material.enabled)";
    if unlit {
        return format!(
            r#"{bindings}
fn sample_unlit_surface(input: VertexOutput) -> vec4<f32> {{ return {color}; }}
fn material_alpha_cutoff(input: VertexOutput) -> f32 {{ return f32(material._acacia_alpha_cutoff); }}"#
        );
    }
    format!(
        r#"{bindings}
fn sample_pbr_surface(input: VertexOutput) -> PbrSurface {{
    return pbr_surface_base(
        {color}, normalize(input.world_normal), 0.0, 0.5, 1.0, vec3<f32>(0.0), 0.04, input.layer_mask,
    );
}}
fn material_double_sided() -> bool {{ return u32(material._acacia_double_sided) != 0u; }}
fn material_alpha_cutoff(input: VertexOutput) -> f32 {{ return f32(material._acacia_alpha_cutoff); }}
fn material_has_clearcoat() -> bool {{ return false; }}
fn material_has_sheen() -> bool {{ return false; }}
fn material_has_anisotropy() -> bool {{ return false; }}
fn material_ior(input: VertexOutput) -> f32 {{ return 1.5; }}
fn material_attenuation_color(input: VertexOutput) -> vec3<f32> {{ return vec3<f32>(1.0); }}
fn material_attenuation_distance(input: VertexOutput) -> f32 {{ return 0.0; }}
"#
    )
}

fn surface_source() -> String {
    provider_source(false)
}

fn surface_descriptor() -> MaterialShaderDescriptor {
    serde_json::from_value(serde_json::json!({
        "schema": MATERIAL_SHADER_SCHEMA,
        "shader": "22222222-2222-2222-2222-222222222222",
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
        "pbr": {}
    }))
    .unwrap()
}

fn compile(
    descriptor: &MaterialShaderDescriptor,
    source: String,
) -> Result<MaterialShader, MaterialShaderCompileError> {
    let kind = SurfaceShaderKind::declared(&descriptor.render).unwrap();
    compile_material_shader_descriptor(
        descriptor,
        &ProjectShaderSource {
            surface: Some(surface_shader_contract(kind)),
            library_key: format!("project://{}", descriptor.shader.id()),
            virtual_path: "assets/shaders/material.wgsl".into(),
            source,
        },
        &BTreeMap::new(),
    )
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
    let unlit = compile(&descriptor, provider_source(true)).unwrap();
    assert_eq!(unlit.render.system_uniforms(), Some(fields));
    assert_ne!(compiled.descriptor_digest, unlit.descriptor_digest);
}

#[test]
fn rejects_missing_mistyped_and_claimed_system_fields() {
    let descriptor = surface_descriptor();
    for source in [
        surface_source().replace(
            "_acacia_alpha_cutoff: f32,\n    _acacia_double_sided: u32",
            "_padding: vec2<u32>",
        ),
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
