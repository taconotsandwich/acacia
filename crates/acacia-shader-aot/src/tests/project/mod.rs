use super::*;

mod surfaces;

const VALID_WGSL: &str = r#"@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 1.0, 1.0);
}
"#;

fn no_imports() -> BTreeMap<String, String> {
    BTreeMap::new()
}

#[test]
fn valid_module_passes() {
    validate_wgsl_source("assets/shaders/tint.wgsl", VALID_WGSL, &no_imports()).expect("valid module should pass");
}

#[test]
fn broken_module_reports_span() {
    let err = validate_wgsl_source(
        "assets/shaders/broken.wgsl",
        "fn oops( -> f32 {\n    return 1.0;\n}\n",
        &no_imports(),
    )
    .expect_err("broken module must fail");
    assert!(matches!(&err, ProjectShaderError::WgslValidation { .. }), "{err:?}");
    let text = err.to_string();
    assert!(
        text.contains("[assets/shaders/broken.wgsl:1]"),
        "expected rewritten span in:\n{text}"
    );
}

#[test]
fn validation_error_reports_span() {
    // Parses fine; fails naga validation (runtime-sized array in uniform space).
    let err = validate_wgsl_source(
        "assets/shaders/types.wgsl",
        "@group(0) @binding(0) var<uniform> data: array<f32>;\n",
        &no_imports(),
    )
    .expect_err("invalid module must fail");
    assert!(matches!(&err, ProjectShaderError::WgslValidation { .. }), "{err:?}");
    let text = err.to_string();
    assert!(
        text.contains("[assets/shaders/types.wgsl:1]"),
        "expected rewritten span in:\n{text}"
    );
}

#[test]
fn import_resolves_against_provider_map() {
    let mut imports = BTreeMap::new();
    imports.insert(
        "assets/shaders/common.wgsl".to_string(),
        "fn luminance(c: vec3<f32>) -> f32 {\n    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));\n}\n".to_string(),
    );
    let source = "#import \"common.wgsl\"\n@fragment\nfn fs_main() -> @location(0) vec4<f32> {\n    let l = luminance(vec3<f32>(1.0, 0.5, 0.25));\n    return vec4<f32>(l, l, l, 1.0);\n}\n";
    validate_wgsl_source("assets/shaders/gray.wgsl", source, &imports)
        .expect("import should resolve relative to the importing asset");
}

#[test]
fn import_error_spans_map_into_imported_asset() {
    let mut imports = BTreeMap::new();
    imports.insert(
        "assets/shaders/common.wgsl".to_string(),
        "fn fine() -> f32 { return 2.0; }\nfn bad( -> f32 {}\n".to_string(),
    );
    let err = validate_wgsl_source(
        "assets/shaders/root.wgsl",
        "#import \"common.wgsl\"\nfn ok() -> f32 { return 1.0; }\n",
        &imports,
    )
    .expect_err("broken import must fail");
    assert!(matches!(&err, ProjectShaderError::WgslValidation { .. }), "{err:?}");
    let text = err.to_string();
    assert!(
        text.contains("[assets/shaders/common.wgsl:2]"),
        "expected span in the imported asset in:\n{text}"
    );
}

#[test]
fn unresolved_import_is_a_clear_error() {
    let err = validate_wgsl_source("assets/shaders/root.wgsl", "#import \"nope.wgsl\"\n", &no_imports())
        .expect_err("missing import must fail");
    assert!(
        matches!(
            &err,
            ProjectShaderError::MissingProjectImport { import_path, .. }
                if import_path == "assets/shaders/nope.wgsl"
        ),
        "{err:?}"
    );
    let text = err.to_string();
    assert!(
        text.contains("does not name a project .wgsl asset"),
        "expected packed-asset guidance in:\n{text}"
    );
}

#[test]
fn public_surface_and_lighting_modules_compose_into_project_shader() {
    let source = format!(
        r#"#import "{SURFACE_SHADER_IMPORT}"
#import "{LIGHTING_SHADER_IMPORT}"

@vertex
fn vs_main(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    return acacia_surface_vertex(input, instance_index);
}}

@fragment
fn fs_main(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    let light = acacia_primary_directional_light(input.layer_mask);
    let diffuse = max(dot(input.world_normal, light.direction), 0.0);
    let lighting = mix(vec3<f32>(1.0), light.color * light.intensity * diffuse, light.weight);
    return vec4<f32>(input.color.rgb * lighting, input.color.a);
}}
"#
    );
    let composed = compose_project_shader(
        &ProjectShaderSource {
            surface: None,
            library_key: "project://surface".to_string(),
            virtual_path: "assets/shaders/surface.wgsl".to_string(),
            source,
        },
        &no_imports(),
    )
    .expect("public ABI modules should compose");

    assert!(!composed.wgsl.contains("#import"));
    assert!(composed.wgsl.contains("struct AcaciaCameraUniforms"));
    assert!(composed.wgsl.contains("struct AcaciaLightBuffer"));
    assert!(composed.wgsl.contains("fn acacia_surface_vertex_at"));
}

#[test]
fn public_shader_namespace_is_reserved_for_engine_modules() {
    let mut imports = BTreeMap::new();
    imports.insert(
        SURFACE_SHADER_IMPORT.to_string(),
        "fn project_override() {}".to_string(),
    );
    let error = validate_wgsl_source(
        "assets/shaders/root.wgsl",
        &format!("#import \"{SURFACE_SHADER_IMPORT}\"\n"),
        &imports,
    )
    .expect_err("project source must not override the engine namespace");
    assert!(
        matches!(&error, ProjectShaderError::ReservedImportPath { .. }),
        "{error:?}"
    );

    let error = validate_wgsl_source("@acacia/render/project.wgsl", "fn project_source() {}\n", &no_imports())
        .expect_err("project root must not claim the engine namespace");
    assert!(
        matches!(&error, ProjectShaderError::ReservedShaderPath { .. }),
        "{error:?}"
    );
}

#[test]
fn unknown_public_module_has_specific_diagnostic() {
    let error = validate_wgsl_source(
        "assets/shaders/root.wgsl",
        "#import \"@acacia/render/missing.wgsl\"\n",
        &no_imports(),
    )
    .expect_err("unknown public module must fail");
    assert!(
        matches!(
            &error,
            ProjectShaderError::MissingPublicImport { import_path, .. }
                if import_path == "@acacia/render/missing.wgsl"
        ),
        "{error:?}"
    );
}

#[test]
fn public_shader_abi_digest_is_nonzero() {
    assert_ne!(project_shader_abi_digest(), [0; 32]);
}

#[test]
fn public_ui_material_module_composes_into_project_shader() {
    let source = format!(
        r#"#import "{UI_MATERIAL_SHADER_IMPORT}"

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> AcaciaUIVertexOutput {{
    return acacia_ui_vertex(vertex_index);
}}

@fragment
fn fs_main(input: AcaciaUIVertexOutput) -> @location(0) vec4<f32> {{
    let cov = acacia_ui_coverage(input);
    let base = vec4<f32>(input.uv.x, input.uv.y, 0.5, max(cov.a, 0.5));
    return acacia_ui_masked_output(input, base);
}}
"#
    );
    let composed = compose_project_shader(
        &ProjectShaderSource {
            surface: None,
            library_key: "project://ui_effect".to_string(),
            virtual_path: "assets/shaders/ui_effect.wgsl".to_string(),
            source,
        },
        &no_imports(),
    )
    .expect("public UI material ABI module should compose");

    assert!(!composed.wgsl.contains("#import"));
    assert!(composed.wgsl.contains("struct AcaciaUIUniforms"));
    assert!(composed.wgsl.contains("fn acacia_ui_vertex"));
    assert!(composed.wgsl.contains("fn acacia_ui_masked_output"));
}

#[test]
fn public_sprite_material_module_composes_into_project_shader() {
    let source = format!(
        r#"#import "{SPRITE_MATERIAL_SHADER_IMPORT}"

@vertex
fn vs_main(input: AcaciaSpriteVertexInput) -> AcaciaSpriteVertexOutput {{
    return acacia_sprite_vertex(input);
}}

@fragment
fn fs_main(input: AcaciaSpriteVertexOutput) -> @location(0) vec4<f32> {{
    let texel = acacia_sprite_sample_straight(input, input.uv);
    let neighbor = acacia_sprite_sample_in_bounds(input, input.uv + acacia_sprite_texel_size());
    let tint = acacia_sprite_tint_linear(input);
    let alpha = max(texel.a, neighbor.a) * tint.a;
    return acacia_sprite_output(input, vec4<f32>(texel.rgb * tint.rgb, alpha));
}}
"#
    );
    let composed = compose_project_shader(
        &ProjectShaderSource {
            surface: None,
            library_key: "project://sprite_fx".to_string(),
            virtual_path: "assets/shaders/sprite_fx.wgsl".to_string(),
            source,
        },
        &no_imports(),
    )
    .expect("public sprite material ABI module should compose");

    assert!(!composed.wgsl.contains("#import"));
    assert!(composed.wgsl.contains("struct AcaciaSpriteViewUniform"));
    assert!(composed.wgsl.contains("fn acacia_sprite_vertex"));
    assert!(composed.wgsl.contains("fn acacia_sprite_sample_in_bounds"));
    assert!(composed.wgsl.contains("fn acacia_sprite_output"));
}
