use acacia_render::material::{MATERIAL_INSTANCE_SCHEMA, MATERIAL_SHADER_SCHEMA};

#[test]
fn pack_bakes_authored_material_shader_and_instance_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "material-shader-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering"]
"#,
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    ensure_import_target(project_dir, &test_target());

    let shader_id = AssetId::new();
    let material_shader_id = AssetId::new();
    let material_instance_id = AssetId::new();
    let texture_id = AssetId::new();
    let source = format!(
        r#"#import "{}"

struct MaterialParams {{
    tint: vec4<f32>,
    rim_width: f32,
    _padding: vec2<f32>,
}};

@group(3) @binding(0)
var<uniform> material: MaterialParams;
@group(3) @binding(1)
var albedo_texture: texture_2d<f32>;
@group(3) @binding(2)
var main_sampler: sampler;

@vertex
fn vs_main(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    let position = input.position + input.normal * material.rim_width;
    return acacia_surface_vertex_at(input, instance_index, position, input.normal);
}}

@fragment
fn fs_main(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    return textureSample(albedo_texture, main_sampler, input.uv) * material.tint;
}}
"#,
        acacia_shader_aot::SURFACE_SHADER_IMPORT
    );
    write_import_output(
        project_dir,
        &test_target(),
        shader_id,
        "stylized.shader-source",
        source.as_bytes(),
    );
    let descriptor = format!(
        r#"type = "acacia.material.materialshader"
schema = {MATERIAL_SHADER_SCHEMA}
shader = "{shader_id}"

[[properties]]
kind = "color"
name = "tint"
default = {{ color = {{ r = 1.0, g = 0.5, b = 0.25, a = 1.0 }} }}

[[properties]]
kind = "float"
name = "rim_width"
default = {{ float = 0.02 }}

[[properties]]
kind = "texture"
name = "albedo_texture"
sampler = "main_sampler"
color_space = "srgb"

[[samplers]]
name = "main_sampler"

[[passes]]
name = "surface"
vertex_entry = "vs_main"
fragment_entry = "fs_main"
"#
    );
    write_import_output_with_dependencies(
        project_dir,
        &test_target(),
        material_shader_id,
        "stylized.material-shader-source",
        &bake_acaciadata(&descriptor),
        &[shader_id],
    );
    let instance = format!(
        r#"type = "acacia.material.materialinstance"
schema = {MATERIAL_INSTANCE_SCHEMA}
shader = "{material_shader_id}"

[properties]
tint = {{ color = {{ r = 0.8, g = 0.6, b = 0.4, a = 1.0 }} }}
rim_width = {{ float = 0.03 }}
albedo_texture = {{ asset = "{texture_id}" }}
"#
    );
    write_import_output_with_dependencies(
        project_dir,
        &test_target(),
        material_instance_id,
        "lapwing.material-instance-source",
        &bake_acaciadata(&instance),
        &[material_shader_id, texture_id],
    );
    write_import_output(
        project_dir,
        &test_target(),
        texture_id,
        "albedo.texture-source",
        b"test-texture",
    );
    let registry_toml = format!(
        "{}{}{}",
        write_registry_toml(&[
            (shader_id, "shaders/stylized.wgsl"),
            (texture_id, "textures/albedo.png"),
        ]),
        registry_entry_with_type(
            material_shader_id,
            "assets/materials/stylized.acaciadata",
            "acacia.material.materialshader",
        ),
        registry_entry_with_type(
            material_instance_id,
            "assets/materials/lapwing.acaciadata",
            "acacia.material.materialinstance",
        ),
    );
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let output = build_and_pack_content_groups(&ctx).unwrap();
    let (_, payload) = read_group_asset(
        &ctx.build_dir.join("data/groups/default.group"),
        material_shader_id,
    );
    let value = acacia_binary::binary_value::decode(&payload).unwrap();
    let material: acacia_render::material::MaterialShader = acacia_binary::from_value(value).unwrap();

    assert_eq!(material.shader.id(), shader_id);
    assert_eq!(material.uniform_size, 32);
    assert_eq!(material.uniform_visibility.bits(), (1 << 0) | (1 << 1));
    assert_eq!(material.properties[0].kind, acacia_render::material::MaterialPropertyKind::Color);
    assert_eq!(material.properties[0].offset, 0);
    assert_eq!(material.properties[1].kind, acacia_render::material::MaterialPropertyKind::Float);
    assert_eq!(material.properties[1].offset, 16);
    let texture = material.properties[2]
        .texture
        .as_ref()
        .filter(|texture| {
            material.properties[2].kind == acacia_render::material::MaterialPropertyKind::Texture
                && texture.binding == 1
                && texture.sampler_binding == 2
        })
        .expect("expected texture property");
    let texture_visibility = texture.visibility;
    assert_eq!(texture_visibility.bits(), 1 << 1);
    assert_eq!(material.samplers[0].binding, 2);
    assert_eq!(material.samplers[0].visibility.bits(), 1 << 1);
    assert_eq!(material.passes[0].name, "surface");
    assert!(material.passes[0].depth_write);
    assert_ne!(material.abi_digest, [0; 32]);
    assert_ne!(material.interface_digest, [0; 32]);
    assert_ne!(material.descriptor_digest, [0; 32]);

    let (_, payload) = read_group_asset(
        &ctx.build_dir.join("data/groups/default.group"),
        material_instance_id,
    );
    let value = acacia_binary::binary_value::decode(&payload).unwrap();
    let instance: acacia_render::material::MaterialInstance = acacia_binary::from_value(value).unwrap();
    assert_eq!(instance.shader.id(), material_shader_id);
    assert_eq!(
        instance.shader_descriptor_digest,
        material.descriptor_digest
    );
    assert_eq!(instance.uniform_words[0], 0.8f32.to_bits());
    assert_eq!(instance.uniform_words[1], 0.6f32.to_bits());
    assert_eq!(instance.uniform_words[2], 0.4f32.to_bits());
    assert_eq!(instance.uniform_words[3], 1.0f32.to_bits());
    assert_eq!(instance.uniform_words[4], 0.03f32.to_bits());
    assert_eq!(instance.textures[0].texture.id(), texture_id);
    assert_eq!(instance.textures[0].binding, 1);
    assert_eq!(instance.textures[0].sampler_binding, 2);
    assert_ne!(instance.value_digest, [0; 32]);

    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("client shader library")).unwrap(),
    )
    .unwrap();
    assert!(library
        .package(&acacia_shader::VariantKey::new(
            format!("project://{shader_id}"),
            Default::default(),
        ))
        .is_ok());
}

/// The material type names are literals, since acacia-build links
/// acacia-render only with its package; they must still name its assets.
#[test]
fn material_type_names_match_the_material_assets() {
    use acacia_core::Asset;

    assert_eq!(
        shader_validation::MATERIAL_SHADER_TYPE_NAME,
        <acacia_render::material::MaterialShader as Asset>::TYPE_NAME
    );
    assert_eq!(
        shader_validation::MATERIAL_INSTANCE_TYPE_NAME,
        <acacia_render::material::MaterialInstance as Asset>::TYPE_NAME
    );
}

#[test]
fn pack_bakes_ui_material_shader_and_instance_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "ui-material-shader-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering", "acacia-ui"]
"#,
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    ensure_import_target(project_dir, &test_target());

    let shader_id = AssetId::new();
    let material_shader_id = AssetId::new();
    let material_instance_id = AssetId::new();
    let source = format!(
        r#"#import "{}"

struct UiMaterialParams {{
    tint: vec4<f32>,
}};

@group(1) @binding(0)
var<uniform> material: UiMaterialParams;

@vertex
fn vs_ui(@builtin(vertex_index) vertex_index: u32) -> AcaciaUiVertexOutput {{
    return acacia_ui_vertex(vertex_index);
}}

@fragment
fn fs_ui(input: AcaciaUiVertexOutput) -> @location(0) vec4<f32> {{
    return acacia_ui_masked_output(input, material.tint);
}}
"#,
        acacia_shader_aot::UI_MATERIAL_SHADER_IMPORT
    );
    write_import_output(
        project_dir,
        &test_target(),
        shader_id,
        "ui_tint.shader-source",
        source.as_bytes(),
    );
    let descriptor = format!(
        r#"type = "acacia.material.materialshader"
schema = {MATERIAL_SHADER_SCHEMA}
shader = "{shader_id}"

[[properties]]
kind = "color"
name = "tint"
default = {{ color = {{ r = 1.0, g = 1.0, b = 1.0, a = 1.0 }} }}

[[passes]]
name = "ui"
phase = "ui"
vertex_entry = "vs_ui"
fragment_entry = "fs_ui"
"#
    );
    write_import_output_with_dependencies(
        project_dir,
        &test_target(),
        material_shader_id,
        "ui_tint.material-shader-source",
        &bake_acaciadata(&descriptor),
        &[shader_id],
    );
    let instance = format!(
        r#"type = "acacia.material.materialinstance"
schema = {MATERIAL_INSTANCE_SCHEMA}
shader = "{material_shader_id}"

[properties]
tint = {{ color = {{ r = 0.2, g = 0.8, b = 0.4, a = 1.0 }} }}
"#
    );
    write_import_output_with_dependencies(
        project_dir,
        &test_target(),
        material_instance_id,
        "ui_tint_instance.material-instance-source",
        &bake_acaciadata(&instance),
        &[material_shader_id],
    );
    let registry_toml = format!(
        "{}{}{}",
        write_registry_toml(&[(shader_id, "shaders/ui_tint.wgsl")]),
        registry_entry_with_type(
            material_shader_id,
            "assets/materials/ui_tint.acaciadata",
            "acacia.material.materialshader",
        ),
        registry_entry_with_type(
            material_instance_id,
            "assets/materials/ui_tint_instance.acaciadata",
            "acacia.material.materialinstance",
        ),
    );
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let _output = build_and_pack_content_groups(&ctx).unwrap();
    let (_, payload) = read_group_asset(
        &ctx.build_dir.join("data/groups/default.group"),
        material_shader_id,
    );
    let value = acacia_binary::binary_value::decode(&payload).unwrap();
    let material: acacia_render::material::MaterialShader = acacia_binary::from_value(value).unwrap();
    assert_eq!(material.passes[0].phase, acacia_render::material::MaterialPassPhase::Ui);
    assert!(!material.passes[0].depth_write);
}
