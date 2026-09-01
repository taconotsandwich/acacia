// Build-time shader compilation and packed particle-effect validation.

/// Minimal manifest with no labels or content groups: every asset lands in
/// the default group, which the shader-validation hook must still cover.
fn write_shader_test_manifest(project_dir: &std::path::Path) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "shader-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-compute"]
"#,
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    ensure_import_target(project_dir, &test_target());
}

/// One `[[assets]]` registry block with an explicit type name, for asset
/// kinds whose canonical type is stamped at import time (particle effects)
/// rather than derived from the path.
fn registry_entry_with_type(id: AssetId, path: &str, type_name: &str) -> String {
    format!(
        "[[assets]]\nid = \"{id}\"\npath = \"{path}\"\nkey = \"project://{path}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"acaciadata\"\n\n[assets.importer.settings]\n\n",
    )
}

const CLEAN_WGSL: &str =
    "@compute @workgroup_size(8, 4, 1)\nfn main(@builtin(global_invocation_id) id: vec3<u32>) {\n    _ = id;\n}\n";

const EFFECT_TOML: &str = r#"
type = "acacia.vfx.particleeffect"
spawn_rate = 5.0
speed_range = [1.0, 2.0]
lifetime_range = [0.5, 1.0]
max_particles = 128

[[modifiers]]
type = "Gravity"
acceleration = [0.0, -9.8, 0.0]

[[modifiers]]
type = "LinearDrag"
drag = 0.1
"#;

fn bake_acaciadata(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).unwrap();
    acacia_binary::binary_value::encode(&value)
}

fn read_group_asset(path: &std::path::Path, asset_id: AssetId) -> (Vec<AssetId>, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap();
    let group = acacia_asset::AssetGroupV1::from_bytes(&bytes).unwrap();
    let compression = match group.compression() {
        acacia_asset::AssetGroupCompressionV1::None => Compression::None,
        acacia_asset::AssetGroupCompressionV1::Lz4 => Compression::Lz4,
        acacia_asset::AssetGroupCompressionV1::Zstd => Compression::Zstd,
    };
    let ids = group
        .records()
        .iter()
        .map(|record| record.asset_id)
        .collect();
    let payload = acacia_loader::decompress(
        group
            .encoded_asset(asset_id)
            .expect("asset must be present in group"),
        compression,
    )
    .unwrap();
    (ids, payload)
}

/// The engine corpus gate itself: every registry variant composes and
/// naga-validates. This is the exact call `cmd_build` makes once per build.
#[test]
fn engine_shader_corpus_step_passes() {
    step_validate_engine_shaders().expect("engine shader corpus must validate");
}

#[test]
fn player_shader_library_follows_resolved_engine_packages() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "shader-selection-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering2d"]
"#,
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    ensure_import_target(project_dir, &test_target());

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let output = step_build_shader_library(&ctx).unwrap();
    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("2D player shader library")).unwrap(),
    )
    .unwrap();
    let names = library
        .iter()
        .map(|(key, _)| key.shader.as_str())
        .collect::<std::collections::BTreeSet<_>>();

    assert_eq!(library.len(), 2);
    assert_eq!(names, std::collections::BTreeSet::from(["sprite"]));
}

/// A project shader is replaced by immutable metadata that points into the
/// combined library; the content group never receives the imported WGSL.
#[test]
fn pack_replaces_project_wgsl_with_baked_shader_asset() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "tint.shader-source",
        CLEAN_WGSL.as_bytes(),
    );
    let registry_toml = write_registry_toml(&[(id, "shaders/tint.wgsl")]);
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let output = build_and_pack_content_groups(&ctx).unwrap();

    let (_, payload) = read_group_asset(&ctx.build_dir.join("data/groups/default.group"), id);
    assert_eq!(&payload[..4], b"ACSA");
    assert!(!payload
        .windows(b"@compute".len())
        .any(|window| window == b"@compute"));

    let asset = acacia_shader::Shader::decode(&payload).unwrap();
    assert_eq!(asset.key().shader, format!("project://{id}"));
    let compute = asset.compute().expect("compute metadata must be baked");
    assert_eq!(compute.kernels()[0].name, "main");
    assert_eq!(compute.kernels()[0].workgroup_size, [8, 4, 1]);

    let library_path = output.library_path.expect("client build must emit library");
    let library =
        acacia_shader::ShaderLibrary::decode(&std::fs::read(library_path).unwrap()).unwrap();
    assert!(library.package(asset.key()).is_ok());
}

#[test]
fn pack_resolves_public_surface_shader_abi() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "surface-shader-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering"]
"#,
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    ensure_import_target(project_dir, &test_target());

    let id = AssetId::new();
    let source = format!(
        r#"#import "{}"

@vertex
fn vs_main(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    return acacia_surface_vertex(input, instance_index);
}}

@fragment
fn fs_main(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    return input.color;
}}
"#,
        acacia_shader_aot::SURFACE_SHADER_IMPORT
    );
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "surface.shader-source",
        source.as_bytes(),
    );
    let registry_toml = write_registry_toml(&[(id, "shaders/surface.wgsl")]);
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let output = build_and_pack_content_groups(&ctx).unwrap();
    let (_, payload) = read_group_asset(&ctx.build_dir.join("data/groups/default.group"), id);
    let asset = acacia_shader::Shader::decode(&payload).unwrap();
    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("client shader library")).unwrap(),
    )
    .unwrap();
    let package = library.package(asset.key()).unwrap();
    let entry_names = package
        .entries()
        .iter()
        .map(|entry| entry.name.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(entry_names, std::collections::BTreeSet::from(["fs_main", "vs_main"]));
}

#[test]
fn pack_bakes_authored_material_shader_metadata() {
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
schema = 1
shader = "{shader_id}"

[[properties]]
kind = "color"
name = "tint"
default = [1.0, 0.5, 0.25, 1.0]

[[properties]]
kind = "float"
name = "rim_width"
default = 0.02

[[properties]]
kind = "texture2d"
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
    let registry_toml = format!(
        "{}{}",
        write_registry_toml(&[(shader_id, "shaders/stylized.wgsl")]),
        registry_entry_with_type(
            material_shader_id,
            "assets/materials/stylized.acaciadata",
            "acacia.material.materialshader",
        )
    );
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let output = build_and_pack_content_groups(&ctx).unwrap();
    let (_, payload) = read_group_asset(
        &ctx.build_dir.join("data/groups/default.group"),
        material_shader_id,
    );
    let value = acacia_binary::binary_value::decode(&payload).unwrap();
    let material: acacia_material::MaterialShader = acacia_binary::from_value(value).unwrap();

    assert_eq!(material.shader.id(), shader_id);
    assert_eq!(material.uniform_size, 32);
    assert!(matches!(
        &material.properties[0],
        acacia_material::MaterialProperty::Color { offset: 0, .. }
    ));
    assert!(matches!(
        &material.properties[1],
        acacia_material::MaterialProperty::Float { offset: 16, .. }
    ));
    assert!(matches!(
        &material.properties[2],
        acacia_material::MaterialProperty::Texture2d {
            binding: 1,
            sampler_binding: 2,
            ..
        }
    ));
    assert_eq!(material.samplers[0].binding, 2);
    assert_eq!(material.passes[0].name, "surface");
    assert!(material.passes[0].depth_write);
    assert_ne!(material.abi_digest, [0; 32]);
    assert_ne!(material.interface_digest, [0; 32]);
    assert_ne!(material.descriptor_digest, [0; 32]);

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

#[test]
fn pack_rejects_compute_wgsl_without_compute_package() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "shader-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering"]
"#,
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    ensure_import_target(project_dir, &test_target());

    let id = AssetId::new();
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "compute.shader-source",
        CLEAN_WGSL.as_bytes(),
    );
    let registry_toml = write_registry_toml(&[(id, "shaders/compute.wgsl")]);
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let error = build_and_pack_content_groups(&ctx)
        .expect_err("compute shaders require the compute package")
        .to_string();
    assert!(error.contains("acacia-compute"), "{error}");
    assert!(error.contains(&format!("project://{id}")), "{error}");
}

/// A broken imported `.wgsl` asset fails the library build with a diagnostic that
/// names the asset file and carries the rewritten `[file:line]` span.
#[test]
fn pack_fails_on_broken_wgsl_asset() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "broken.shader-source",
        b"fn oops( -> f32 {\n    return 1.0;\n}\n",
    );
    let registry_toml = write_registry_toml(&[(id, "shaders/broken.wgsl")]);
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = build_and_pack_content_groups(&ctx)
        .expect_err("broken shader must fail the pack step")
        .to_string();

    assert!(
        err.contains("shader 'assets/shaders/broken.wgsl'"),
        "error must name the asset file:\n{err}"
    );
    assert!(
        err.contains("[assets/shaders/broken.wgsl:1]"),
        "error must carry the rewritten span:\n{err}"
    );
}

/// `#import` resolves across authored group labels at build time. Only the
/// entry-point root is packed; its include is absent from groups and catalog.
#[test]
fn pack_resolves_imports_across_packed_shaders() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id_root = AssetId::new();
    let id_common = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "shader-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering"]

[assets.labels]
fx = ["{id_root}"]

[assets.content_groups.fx]
labels = ["fx"]
always_loaded = false
compression = "lz4"
"#,
        ),
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    write_import_output(
        project_dir,
        &test_target(),
        id_root,
        "gray.shader-source",
        b"#import \"common.wgsl\"\n@fragment\nfn fs_main() -> @location(0) vec4<f32> {\n    let l = luminance(vec3<f32>(1.0, 0.5, 0.25));\n    return vec4<f32>(l, l, l, 1.0);\n}\n",
    );
    write_import_output(
        project_dir,
        &test_target(),
        id_common,
        "common.shader-source",
        b"fn luminance(c: vec3<f32>) -> f32 {\n    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));\n}\n",
    );
    let registry_toml = write_registry_toml(&[
        (id_root, "shaders/gray.wgsl"),
        (id_common, "shaders/common.wgsl"),
    ]);
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    build_and_pack_content_groups(&ctx).unwrap();

    let fx_path = ctx.build_dir.join("data/groups/fx.group");
    let (ids, payload) = read_group_asset(&fx_path, id_root);
    assert_eq!(ids, vec![id_root]);
    assert_eq!(&payload[..4], b"ACSA");
    assert!(!ctx.build_dir.join("data/groups/default.group").exists());

    step_generate_catalog(&ctx).unwrap();
    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.build_dir.join("data/catalog.bin")).unwrap())
            .unwrap();
    assert!(catalog.resolve_id(id_root).is_some());
    assert!(catalog.resolve_id(id_common).is_none());
}

/// An `#import` that names no project `.wgsl` build input is a hard failure.
#[test]
fn pack_fails_on_unresolved_wgsl_import() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "root.shader-source",
        b"#import \"nope.wgsl\"\n",
    );
    let registry_toml = write_registry_toml(&[(id, "shaders/root.wgsl")]);
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = build_and_pack_content_groups(&ctx)
        .expect_err("unresolved import must fail the pack step")
        .to_string();

    assert!(
        err.contains("does not name a project .wgsl asset"),
        "expected project-asset guidance in:\n{err}"
    );
    assert!(err.contains("assets/shaders/root.wgsl"), "{err}");
}

/// A packed particle-effect document inserts its exact modifier-derived
/// `particle_sim` variant into the runtime library.
#[test]
fn pack_bakes_binary_particle_effect_variant() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    let imported = bake_acaciadata(EFFECT_TOML);
    assert_eq!(&imported[..4], b"AVAL");
    assert!(std::str::from_utf8(&imported).is_err());
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "sparks.particle-source",
        &imported,
    );
    let registry_toml = format!(
        "schema = 2\n\n{}",
        registry_entry_with_type(
            id,
            "assets/effects/sparks.acaciadata",
            "acacia.vfx.particleeffect",
        )
    );
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let output = build_and_pack_content_groups(&ctx).unwrap();

    assert!(ctx.build_dir.join("data/groups/default.group").exists());
    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("client shader library")).unwrap(),
    )
    .unwrap();
    let defines = ["MOD_DRAG".to_string(), "MOD_GRAVITY".to_string()]
        .into_iter()
        .collect();
    let key = acacia_shader::VariantKey::new("vfx_particle_sim", defines);
    assert!(library.package(&key).is_ok());
}

#[test]
fn particle_effect_filter_matches_runtime_type_names() {
    assert!(
        shader_validation::is_particle_effect_type_name("acacia.vfx.particleeffect"),
        "the catalog id the importer stamps must reach shader validation"
    );
    for type_name in [
        "ParticleEffect",
        std::any::type_name::<acacia_vfx::ParticleEffect>(),
        "acacia.vfx.ParticleEffect",
        "example.ParticleEffect",
    ] {
        assert!(
            !shader_validation::is_particle_effect_type_name(type_name),
            "a type name that is not the catalog id must not be classified: {type_name}"
        );
    }
}

/// An invalid binary particle-effect output fails the pack step with a
/// diagnostic naming the asset file.
#[test]
fn pack_fails_on_invalid_particle_effect_import_output() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    let imported = bake_acaciadata(
        "type = \"acacia.vfx.particleeffect\"\nspawn_rate = \"not a number\"\n",
    );
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "bad.particle-source",
        &imported,
    );
    let registry_toml = format!(
        "schema = 2\n\n{}",
        registry_entry_with_type(
            id,
            "assets/effects/bad.acaciadata",
            "acacia.vfx.particleeffect",
        )
    );
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = build_and_pack_content_groups(&ctx)
        .expect_err("unparseable effect must fail the pack step")
        .to_string();

    assert!(
        err.contains("particle effect 'assets/effects/bad.acaciadata'"),
        "error must name the asset file:\n{err}"
    );
    assert!(
        err.contains("failed to decode imported binary output"),
        "{err}"
    );
}
