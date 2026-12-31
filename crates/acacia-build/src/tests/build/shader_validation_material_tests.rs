use acacia_render::material::{MATERIAL_INSTANCE_SCHEMA, MATERIAL_SHADER_SCHEMA};

struct MaterialFixtureIds {
    include_id: AssetId,
    shader_id: AssetId,
    material_shader_id: AssetId,
    material_instance_id: AssetId,
    texture_id: AssetId,
}

fn stylized_surface_wgsl(with_include: bool) -> String {
    let include_line = if with_include { "#import \"common.wgsl\"\n" } else { "" };
    let tint_expr = if with_include {
        "scale_tint(material.tint)"
    } else {
        "material.tint"
    };
    format!(
        r#"#import "{}"
{include_line}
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
    return textureSample(albedo_texture, main_sampler, input.uv) * {tint_expr};
}}
"#,
        acacia_shader_aot::SURFACE_SHADER_IMPORT
    )
}

fn stylized_material_shader_toml(shader_ref: &str) -> String {
    format!(
        r#"type = "acacia.material.materialshader"
schema = {MATERIAL_SHADER_SCHEMA}
shader = "{shader_ref}"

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
    )
}

fn stylized_material_instance_toml(material_shader_ref: &str, texture_ref: &str) -> String {
    format!(
        r#"type = "acacia.material.materialinstance"
schema = {MATERIAL_INSTANCE_SCHEMA}
shader = "{material_shader_ref}"

[properties]
tint = {{ color = {{ r = 0.8, g = 0.6, b = 0.4, a = 1.0 }} }}
rim_width = {{ float = 0.03 }}
albedo_texture = {{ asset = "{texture_ref}" }}
"#
    )
}

fn write_material_source_project(project_dir: &Path, packages: &[&str]) {
    let packages_toml = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project_dir.join("material-shader-test.acaprj"),
        format!(
            "[project]\n[engine]\nversion = \"0.1.0\"\n\n\
             [engine.packages]\nenabled = [{packages_toml}]\n"
        ),
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets/shaders")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/materials")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/textures")).unwrap();
    std::fs::write(
        project_dir.join("assets/shaders/common.wgsl"),
        b"fn scale_tint(c: vec4<f32>) -> vec4<f32> { return c; }\n",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/shaders/stylized.wgsl"),
        stylized_surface_wgsl(true),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/textures/albedo.png"),
        include_bytes!("fixtures/compression.png"),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/materials/stylized.acaciadata"),
        stylized_material_shader_toml("project://assets/shaders/stylized.wgsl"),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/materials/lapwing.acaciadata"),
        stylized_material_instance_toml(
            "project://assets/materials/stylized.acaciadata",
            "project://assets/textures/albedo.png",
        ),
    )
    .unwrap();
}

fn resolve_material_fixture_ids(project_dir: &Path) -> MaterialFixtureIds {
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let id_of = |path: &str| {
        store
            .registry()
            .lookup_by_path(path)
            .unwrap_or_else(|| panic!("expected registered asset at {path}"))
            .id()
    };
    MaterialFixtureIds {
        include_id: id_of("assets/shaders/common.wgsl"),
        shader_id: id_of("assets/shaders/stylized.wgsl"),
        material_shader_id: id_of("assets/materials/stylized.acaciadata"),
        material_instance_id: id_of("assets/materials/lapwing.acaciadata"),
        texture_id: id_of("assets/textures/albedo.png"),
    }
}

fn import_for_build_report(ctx: &BuildContext) -> acacia_import::ImportReport {
    let service = assets::project_import_service_with_worker(ctx, Some(fixture_import_worker_path())).unwrap();
    let (_, report) = service.import_all_report().unwrap();
    report
}

#[test]
fn pack_bakes_authored_material_shader_and_instance_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_material_source_project(project_dir, &["acacia-rendering"]);

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let report = import_for_build_report(&ctx);
    assert!(report.project_materials.compiled);
    assert_eq!(report.project_materials.shader_backend_compiles, 1);
    assert_eq!(report.project_materials.material_shader_compiles, 1);
    assert_eq!(report.project_materials.material_instance_compiles, 1);
    let ids = resolve_material_fixture_ids(project_dir);
    let before_generation = acacia_asset::ProjectImportStore::open(project_dir)
        .unwrap()
        .generation_sha256()
        .cloned();

    let output = build_and_pack_content_groups(&ctx).unwrap();
    assert_eq!(
        acacia_asset::ProjectImportStore::open(project_dir)
            .unwrap()
            .generation_sha256()
            .cloned(),
        before_generation,
        "acacia-build must never write the import store"
    );

    let (_, payload) = read_group_asset(
        &ctx.paths.product_dir().join("data/groups/default.group"),
        ids.material_shader_id,
    );
    let value = acacia_binary::binary_value::decode(&payload).unwrap();
    let material: acacia_render::material::MaterialShader = acacia_binary::from_value(value).unwrap();

    assert_eq!(material.shader.id(), ids.shader_id);
    assert_eq!(material.uniform_size, 32);
    assert_eq!(material.uniform_visibility.bits(), (1 << 0) | (1 << 1));
    assert_eq!(
        material.properties[0].kind,
        acacia_render::material::MaterialPropertyKind::Color
    );
    assert_eq!(material.properties[0].offset, 0);
    assert_eq!(
        material.properties[1].kind,
        acacia_render::material::MaterialPropertyKind::Float
    );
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
    assert_eq!(material.render.explicit_passes().unwrap()[0].name, "surface");
    assert!(material.render.explicit_passes().unwrap()[0].depth_write);
    assert_ne!(material.abi_digest, [0; 32]);
    assert_ne!(material.interface_digest, [0; 32]);
    assert_ne!(material.descriptor_digest, [0; 32]);

    let (_, payload) = read_group_asset(
        &ctx.paths.product_dir().join("data/groups/default.group"),
        ids.material_instance_id,
    );
    let value = acacia_binary::binary_value::decode(&payload).unwrap();
    let instance: acacia_render::material::MaterialInstance = acacia_binary::from_value(value).unwrap();
    let words = acacia_render::engine::material_instance_uniform_words(&instance);
    let textures = acacia_render::engine::material_instance_textures(&instance);
    assert_eq!(
        acacia_render::engine::material_instance_shader(&instance).id(),
        ids.material_shader_id
    );
    assert_eq!(
        acacia_render::engine::material_instance_shader_descriptor_digest(&instance),
        material.descriptor_digest
    );
    assert_eq!(words[0], 0.8f32.to_bits());
    assert_eq!(words[1], 0.6f32.to_bits());
    assert_eq!(words[2], 0.4f32.to_bits());
    assert_eq!(words[3], 1.0f32.to_bits());
    assert_eq!(words[4], 0.03f32.to_bits());
    assert_eq!(textures[0].texture.id(), ids.texture_id);
    assert_eq!(textures[0].binding, 1);
    assert_eq!(textures[0].sampler_binding, 2);
    assert_ne!(
        acacia_render::engine::material_instance_value_digest(&instance),
        [0; 32]
    );

    // Project and engine shader variants merge into shaders.acsl.
    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("client shader library")).unwrap(),
    )
    .unwrap();
    assert!(
        library
            .package(&acacia_shader::VariantKey::new(
                format!("project://{}", ids.shader_id),
                Default::default(),
            ))
            .is_ok()
    );
    assert!(
        library.iter().any(|(key, _)| !key.shader.starts_with("project://")),
        "merged shaders.acsl must retain engine shader variants"
    );

    // Include-only WGSL is marked BuildOnly and excluded from catalog.bin.
    step_generate_catalog(&ctx).unwrap();
    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap()).unwrap();
    assert!(catalog.resolve_id(ids.shader_id).is_some());
    assert!(catalog.resolve_id(ids.material_shader_id).is_some());
    assert!(catalog.resolve_id(ids.material_instance_id).is_some());
    assert!(catalog.resolve_id(ids.include_id).is_none());
}

#[test]
fn build_warns_that_no_renderer_draws_a_custom_material_pass_tag() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_material_source_project(project_dir, &["acacia-rendering"]);
    let descriptor = stylized_material_shader_toml("project://assets/shaders/stylized.wgsl")
        + r#"
[[passes]]
name = "outline"
phase = "outline"
vertex_entry = "vs_main"
fragment_entry = "fs_main"
"#;
    std::fs::write(project_dir.join("assets/materials/stylized.acaciadata"), descriptor).unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let report = import_for_build_report(&ctx);
    assert_eq!(report.project_materials.material_shader_compiles, 1);

    let shaders = build_and_pack_content_groups(&ctx).unwrap();
    let material = "assets/materials/stylized.acaciadata";
    let outline = acacia_render::material::MaterialPassTag::new("outline");
    assert_eq!(
        shaders.material_pass_tags,
        std::collections::BTreeMap::from([
            (
                acacia_render::material::MaterialPassTag::OPAQUE,
                std::collections::BTreeSet::from([material.to_owned()]),
            ),
            (outline, std::collections::BTreeSet::from([material.to_owned()])),
        ])
    );

    let (renderers, _) = step_write_runtime_manifest(&ctx).unwrap();
    assert_eq!(
        material_pass_tag_warnings(&ctx, &renderers, &shaders),
        [
            format!(
                "the default Camera3D renderer skips the material passes tagged 'outline': \
                 it draws only the built-in tags (in {material})"
            ),
            format!("no renderer in the project draws the material passes tagged 'outline' (in {material})"),
        ]
    );
}

#[test]
fn build_reuses_stage2_client_outputs_without_recompiling() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_material_source_project(project_dir, &["acacia-rendering"]);

    let initial_ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&initial_ctx).unwrap();
    let ids = resolve_material_fixture_ids(project_dir);

    // Label the include-only WGSL explicitly to verify labeled BuildOnly assets
    // are skipped rather than treated as missing outputs.
    let extra = format!(
        "\n[assets.labels]\nshaders = [\"{}\", \"{}\"]\n\n\
         [assets.content_groups.shaders]\nlabels = [\"shaders\"]\ncompression = \"lz4\"\n",
        ids.shader_id, ids.include_id
    );
    std::fs::write(
        acacia_project::manifest::find_project_manifest(project_dir).unwrap(),
        format!(
            "[project]\n[engine]\nversion = \"0.1.0\"\n\n\
             [engine.packages]\nenabled = [\"acacia-rendering\"]\n{extra}"
        ),
    )
    .unwrap();

    // Delete caches/shaders/ before building: reusing Stage 2 must not invoke
    // the project shader compiler or recreate caches/shaders/.
    let cache_dir = acacia_paths::project_shaders_dir(project_dir);
    assert!(cache_dir.is_dir());
    std::fs::remove_dir_all(&cache_dir).unwrap();
    let before_generation = acacia_asset::ProjectImportStore::open(project_dir)
        .unwrap()
        .generation_sha256()
        .cloned();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let output = build_and_pack_content_groups(&ctx).unwrap();
    assert!(
        !cache_dir.exists(),
        "reusing Stage 2 outputs must not invoke the project shader compiler"
    );
    assert_eq!(
        acacia_asset::ProjectImportStore::open(project_dir)
            .unwrap()
            .generation_sha256()
            .cloned(),
        before_generation,
        "reusing Stage 2 outputs must not write the import store"
    );

    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("client shader library")).unwrap(),
    )
    .unwrap();
    assert!(
        library
            .package(&acacia_shader::VariantKey::new(
                format!("project://{}", ids.shader_id),
                Default::default(),
            ))
            .is_ok()
    );
    assert!(library.iter().any(|(key, _)| !key.shader.starts_with("project://")));

    let (group_ids, shader_payload) = read_group_asset(
        &ctx.paths.product_dir().join("data/groups/shaders.group"),
        ids.shader_id,
    );
    assert_eq!(group_ids, vec![ids.shader_id]);
    assert_eq!(&shader_payload[..4], b"ACSA");

    step_generate_catalog(&ctx).unwrap();
    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap()).unwrap();
    assert!(catalog.resolve_id(ids.shader_id).is_some());
    assert!(catalog.resolve_id(ids.include_id).is_none());
    assert!(catalog.resolve_id(ids.material_shader_id).is_some());
    assert!(catalog.resolve_id(ids.material_instance_id).is_some());
}

#[test]
fn editor_import_warms_disk_cache_for_client_and_tool_builds() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_material_source_project(project_dir, &["acacia-rendering"]);

    // Warm caches/shaders/ through the real Editor import pipeline ([Ash, Wgpu]).
    let editor_target = acacia_asset::ImportTarget::for_role("linux", ImportRole::Editor).unwrap();
    let editor_service = acacia_import::ProjectImportService::open_with_registry_validation_mode(
        project_dir,
        acacia_asset::RuntimeRole::Client,
        &editor_target,
        acacia_import::RegistryValidationMode::Strict,
        acacia_import::ImportPreparationControl {
            worker: Some(fixture_import_worker_path()),
            ..Default::default()
        },
    )
    .unwrap();
    let (_, editor_report) = editor_service.import_all_report().unwrap();
    assert!(editor_report.project_materials.compiled);
    assert_eq!(editor_report.project_materials.shader_backend_compiles, 2);
    assert_eq!(editor_report.project_materials.material_shader_compiles, 1);
    assert_eq!(editor_report.project_materials.material_instance_compiles, 1);
    drop(editor_service);

    // Client build's import step hits the warmed disk cache for Ash and both materials.
    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let client_report = import_for_build_report(&ctx);
    assert!(client_report.project_materials.compiled);
    assert_eq!(client_report.project_materials.shader_backend_compiles, 0);
    assert_eq!(client_report.project_materials.shader_backend_cache_hits, 1);
    assert_eq!(client_report.project_materials.material_shader_compiles, 0);
    assert_eq!(client_report.project_materials.material_shader_cache_hits, 1);
    assert_eq!(client_report.project_materials.material_instance_compiles, 0);
    assert_eq!(client_report.project_materials.material_instance_cache_hits, 1);

    let ids = resolve_material_fixture_ids(project_dir);
    let output = build_and_pack_content_groups(&ctx).unwrap();
    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("client shader library")).unwrap(),
    )
    .unwrap();
    assert!(
        library
            .package(&acacia_shader::VariantKey::new(
                format!("project://{}", ids.shader_id),
                Default::default(),
            ))
            .is_ok()
    );

    // Switching the project to `kind = "tool"` requires [Ash, Wgpu]. Without
    // re-importing, the build fails naming the target rather than repairing it.
    std::fs::write(
        project_dir.join("material-shader-test.acaprj"),
        "[project]\nkind = \"tool\"\n[engine]\nversion = \"0.1.0\"\n\n\
         [engine.packages]\nenabled = [\"acacia-rendering\"]\n",
    )
    .unwrap();
    let tool_ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let tool_target = tool_ctx.import_target().unwrap();
    let stale_err = step_build_shader_library(&tool_ctx)
        .expect_err("stale Stage 2 compilation after ProjectKind change must fail")
        .to_string();
    assert!(stale_err.contains(&tool_target.cache_key()), "{stale_err}");

    // Running the build's import step for the tool project hits caches/shaders/
    // for both backends and both materials with zero new compilations.
    let tool_report = import_for_build_report(&tool_ctx);
    assert!(tool_report.project_materials.compiled);
    assert_eq!(tool_report.project_materials.shader_backend_compiles, 0);
    assert_eq!(tool_report.project_materials.shader_backend_cache_hits, 2);
    assert_eq!(tool_report.project_materials.material_shader_compiles, 0);
    assert_eq!(tool_report.project_materials.material_shader_cache_hits, 1);
    assert_eq!(tool_report.project_materials.material_instance_compiles, 0);
    assert_eq!(tool_report.project_materials.material_instance_cache_hits, 1);
    step_build_shader_library(&tool_ctx).unwrap();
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

#[cfg(feature = "acacia-ui")]
#[test]
fn pack_bakes_ui_material_shader_and_instance_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("ui-material-shader-test.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering", "acacia-ui"]
"#,
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets/shaders")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/materials")).unwrap();

    let source = format!(
        r#"#import "{}"

struct UIMaterialParams {{
    tint: vec4<f32>,
}};

@group(1) @binding(0)
var<uniform> material: UIMaterialParams;

@vertex
fn vs_ui(@builtin(vertex_index) vertex_index: u32) -> AcaciaUIVertexOutput {{
    return acacia_ui_vertex(vertex_index);
}}

@fragment
fn fs_ui(input: AcaciaUIVertexOutput) -> @location(0) vec4<f32> {{
    return acacia_ui_masked_output(input, material.tint);
}}
"#,
        acacia_shader_aot::UI_MATERIAL_SHADER_IMPORT
    );
    std::fs::write(project_dir.join("assets/shaders/ui_tint.wgsl"), source).unwrap();
    let descriptor = format!(
        r#"type = "acacia.material.materialshader"
schema = {MATERIAL_SHADER_SCHEMA}
shader = "project://assets/shaders/ui_tint.wgsl"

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
    std::fs::write(project_dir.join("assets/materials/ui_tint.acaciadata"), descriptor).unwrap();
    let instance = format!(
        r#"type = "acacia.material.materialinstance"
schema = {MATERIAL_INSTANCE_SCHEMA}
shader = "project://assets/materials/ui_tint.acaciadata"

[properties]
tint = {{ color = {{ r = 0.2, g = 0.8, b = 0.4, a = 1.0 }} }}
"#
    );
    std::fs::write(
        project_dir.join("assets/materials/ui_tint_instance.acaciadata"),
        instance,
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();
    let material_shader_id = acacia_asset::ProjectImportStore::open(project_dir)
        .unwrap()
        .registry()
        .lookup_by_path("assets/materials/ui_tint.acaciadata")
        .unwrap()
        .id();

    let _output = build_and_pack_content_groups(&ctx).unwrap();
    let (_, payload) = read_group_asset(
        &ctx.paths.product_dir().join("data/groups/default.group"),
        material_shader_id,
    );
    let value = acacia_binary::binary_value::decode(&payload).unwrap();
    let material: acacia_render::material::MaterialShader = acacia_binary::from_value(value).unwrap();
    assert_eq!(
        material.render.explicit_passes().unwrap()[0].tag,
        acacia_render::material::MaterialPassTag::UI
    );
    assert!(!material.render.explicit_passes().unwrap()[0].depth_write);
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn pack_ships_every_authored_surface_variant_the_import_compiled() {
    use acacia_material::surface_variants::SurfaceShaderKind;

    for (kind, declaration, provider) in [
        (
            SurfaceShaderKind::Unlit,
            "unlit",
            r#"
fn sample_unlit_surface(input: VertexOutput) -> vec4<f32> { return material.tint; }
fn material_alpha_cutoff(input: VertexOutput) -> f32 { return material._acacia_alpha_cutoff; }
"#,
        ),
        (
            SurfaceShaderKind::Pbr,
            "pbr",
            r#"
fn sample_pbr_surface(input: VertexOutput) -> PbrSurface {
    return pbr_surface_base(
        material.tint, normalize(input.world_normal), 0.0, 0.5, 1.0, vec3<f32>(0.0), 0.04, input.layer_mask,
    );
}
fn material_double_sided() -> bool { return material._acacia_double_sided != 0u; }
fn material_alpha_cutoff(input: VertexOutput) -> f32 { return material._acacia_alpha_cutoff; }
fn material_has_clearcoat() -> bool { return false; }
fn material_has_sheen() -> bool { return false; }
fn material_has_anisotropy() -> bool { return false; }
fn material_ior(input: VertexOutput) -> f32 { return 1.5; }
fn material_attenuation_color(input: VertexOutput) -> vec3<f32> { return vec3<f32>(1.0); }
fn material_attenuation_distance(input: VertexOutput) -> f32 { return 0.0; }
"#,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();
        let shader_path = "assets/surface.wgsl";
        write_surface_project(
            project_dir,
            "['acacia-rendering3d']",
            shader_path,
            declaration,
            provider,
        );
        let ctx = BuildContext::new(
            project_dir,
            BuildProfile::Dev,
            TargetPlatform::Linux,
            RuntimeRole::Client,
            None,
        )
        .unwrap();
        let report = import_for_build_report(&ctx);
        assert_eq!(
            report.project_materials.shader_backend_compiles,
            kind.define_sets().len()
        );

        let output = build_and_pack_content_groups(&ctx).unwrap();
        let library =
            acacia_shader::ShaderLibrary::decode(&std::fs::read(output.library_path.unwrap()).unwrap()).unwrap();
        let shader = registered_asset_id(project_dir, shader_path);
        let material = registered_asset_id(project_dir, "assets/surface.acaciadata");
        let name = format!("project://{shader}");
        assert_eq!(
            library.iter().filter(|(key, _)| key.shader == name).count(),
            kind.define_sets().len()
        );
        for defines in kind.define_sets() {
            let key = acacia_shader::VariantKey::new(&name, defines.iter().map(|define| (*define).into()).collect());
            assert!(library.package(&key).is_ok(), "missing {key:?}");
        }

        let (_, payload) = read_group_asset(&ctx.paths.product_dir().join("data/groups/default.group"), material);
        let compiled: acacia_render::material::MaterialShader =
            acacia_binary::from_value(acacia_binary::binary_value::decode(&payload).unwrap()).unwrap();
        assert_eq!(compiled.render.system_uniforms().unwrap().alpha_cutoff_offset, 16);
        assert!(compiled.render.explicit_passes().is_none());
    }
}

#[test]
fn builds_without_graphics_leave_authored_surfaces_out() {
    for (role, packages, shader_path) in [
        (RuntimeRole::Client, "[]", "assets/surface.txt"),
        (RuntimeRole::Server, "['acacia-rendering']", "assets/surface.wgsl"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();
        write_surface_project(project_dir, packages, shader_path, "unlit", "this is not WGSL");
        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux, role, None).unwrap();
        step_import(&ctx).unwrap();

        let output = build_and_pack_content_groups(&ctx).unwrap();
        assert!(output.library_path.is_none());
        step_generate_catalog(&ctx).unwrap();
        let catalog =
            BinaryCatalog::from_bytes(&std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap())
                .unwrap();
        let material = registered_asset_id(project_dir, "assets/surface.acaciadata");
        assert!(catalog.resolve_id(material).is_none());
    }
}

fn write_surface_project(project_dir: &Path, packages: &str, shader_path: &str, declaration: &str, provider: &str) {
    std::fs::write(
        project_dir.join("surface-test.acaprj"),
        format!("[project]\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = {packages}\n"),
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    std::fs::write(
        project_dir.join(shader_path),
        format!(
            r#"struct Params {{ tint: vec4<f32>, _acacia_alpha_cutoff: f32, _acacia_double_sided: u32 }};
@group(3) @binding(0) var<uniform> material: Params;
{provider}"#
        ),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/surface.acaciadata"),
        format!(
            r#"type = 'acacia.material.materialshader'
schema = {MATERIAL_SHADER_SCHEMA}
shader = 'project://{shader_path}'
[[properties]]
kind = 'color'
name = 'tint'
default = {{ color = {{ r = 0.2, g = 0.4, b = 0.6, a = 1.0 }} }}
[{declaration}]
"#
        ),
    )
    .unwrap();
}

fn registered_asset_id(project_dir: &Path, path: &str) -> AssetId {
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    store.registry().lookup_by_path(path).unwrap().id()
}
