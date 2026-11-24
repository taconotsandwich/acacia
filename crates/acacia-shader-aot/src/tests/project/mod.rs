use super::*;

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
    validate_wgsl_source("assets/shaders/tint.wgsl", VALID_WGSL, &no_imports())
        .expect("valid module should pass");
}

#[test]
fn broken_module_reports_span() {
    let err = validate_wgsl_source(
        "assets/shaders/broken.wgsl",
        "fn oops( -> f32 {\n    return 1.0;\n}\n",
        &no_imports(),
    )
    .expect_err("broken module must fail");
    assert!(
        err.contains("[assets/shaders/broken.wgsl:1]"),
        "expected rewritten span in:\n{err}"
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
    assert!(
        err.contains("[assets/shaders/types.wgsl:1]"),
        "expected rewritten span in:\n{err}"
    );
}

#[test]
fn import_resolves_against_provider_map() {
    let mut imports = BTreeMap::new();
    imports.insert(
            "assets/shaders/common.wgsl".to_string(),
            "fn luminance(c: vec3<f32>) -> f32 {\n    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));\n}\n"
                .to_string(),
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
    assert!(
        err.contains("[assets/shaders/common.wgsl:2]"),
        "expected span in the imported asset in:\n{err}"
    );
}

#[test]
fn unresolved_import_is_a_clear_error() {
    let err = validate_wgsl_source(
        "assets/shaders/root.wgsl",
        "#import \"nope.wgsl\"\n",
        &no_imports(),
    )
    .expect_err("missing import must fail");
    assert!(
        err.contains("does not name a project .wgsl asset"),
        "expected packed-asset guidance in:\n{err}"
    );
    assert!(err.contains("assets/shaders/nope.wgsl"), "{err}");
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
    let light = acacia_primary_directional_light();
    let diffuse = max(dot(input.world_normal, light.direction), 0.0);
    let lighting = mix(vec3<f32>(1.0), light.color * light.intensity * diffuse, light.weight);
    return vec4<f32>(input.color.rgb * lighting, input.color.a);
}}
"#
    );
    let composed = compose_project_shader(
        &ProjectShaderSource {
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

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn public_shader_struct_layouts_match_runtime_buffers() {
    // The camera module, imported on its own and again through the surface
    // ABI, declares its block once, or the composed shader would not parse.
    let source = format!(
        "#import \"{CAMERA_SHADER_IMPORT}\"\n#import \"{SURFACE_SHADER_IMPORT}\"\n\
         #import \"{LIGHTING_SHADER_IMPORT}\"\n"
    );
    let composed = compose_project_shader(
        &ProjectShaderSource {
            library_key: "project://layout".to_string(),
            virtual_path: "assets/shaders/layout.wgsl".to_string(),
            source,
        },
        &no_imports(),
    )
    .expect("public ABI modules should compose");
    let module = naga::front::wgsl::parse_str(&composed.wgsl).unwrap();
    let mut layouter = naga::proc::Layouter::default();
    layouter.update(module.to_ctx()).unwrap();
    let reflected_size = |name: &str| {
        let (handle, _) = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("missing public ABI type {name}"));
        layouter[handle].size
    };

    assert_eq!(
        reflected_size("AcaciaCameraUniforms"),
        std::mem::size_of::<acacia_material::CameraUniforms>() as u32
    );
    assert_eq!(
        reflected_size("AcaciaInstanceData"),
        std::mem::size_of::<acacia_render3d::InstanceData>() as u32
    );
    assert_eq!(
        reflected_size("AcaciaGpuLight"),
        std::mem::size_of::<acacia_material::GpuLight3D>() as u32
    );
    assert_eq!(
        reflected_size("AcaciaLightBuffer"),
        16 + (acacia_material::MAX_LIGHTS_3D as u32)
            * std::mem::size_of::<acacia_material::GpuLight3D>() as u32
    );

    // Each camera member sits where the runtime buffer writes it.
    let members = module
        .types
        .iter()
        .find_map(|(_, ty)| match &ty.inner {
            naga::TypeInner::Struct { members, .. }
                if ty.name.as_deref() == Some("AcaciaCameraUniforms") =>
            {
                Some(members.clone())
            }
            _ => None,
        })
        .expect("the camera module declares AcaciaCameraUniforms");
    let reflected: Vec<(&str, u32)> = members
        .iter()
        .map(|member| (member.name.as_deref().unwrap_or(""), member.offset))
        .collect();

    use acacia_material::CameraUniforms as Uniforms;
    use std::mem::offset_of;
    let runtime = [
        ("view", offset_of!(Uniforms, view)),
        ("proj", offset_of!(Uniforms, proj)),
        ("view_proj", offset_of!(Uniforms, view_proj)),
        ("inv_view_proj", offset_of!(Uniforms, inv_view_proj)),
        ("camera_position", offset_of!(Uniforms, camera_position)),
        ("near", offset_of!(Uniforms, near)),
        ("far", offset_of!(Uniforms, far)),
        ("frame_index", offset_of!(Uniforms, frame_index)),
        ("_padding", offset_of!(Uniforms, _padding)),
        ("pre_exposure", offset_of!(Uniforms, pre_exposure)),
        (
            "unjittered_view_proj",
            offset_of!(Uniforms, unjittered_view_proj),
        ),
        ("prev_view_proj", offset_of!(Uniforms, prev_view_proj)),
        ("jitter", offset_of!(Uniforms, jitter)),
        ("prev_jitter", offset_of!(Uniforms, prev_jitter)),
    ]
    .map(|(name, offset)| (name, offset as u32));
    assert_eq!(reflected, runtime);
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
    assert!(error.contains("reserved '@acacia/' namespace"), "{error}");

    let error = validate_wgsl_source(
        "@acacia/render/project.wgsl",
        "fn project_source() {}\n",
        &no_imports(),
    )
    .expect_err("project root must not claim the engine namespace");
    assert!(error.contains("reserved '@acacia/' namespace"), "{error}");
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
        error.contains("does not name a public Acacia shader module"),
        "{error}"
    );
}

#[test]
fn public_shader_abi_digest_is_nonzero() {
    assert_ne!(project_shader_abi_digest(), [0; 32]);
}
