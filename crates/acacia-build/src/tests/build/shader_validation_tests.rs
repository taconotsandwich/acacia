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

#[cfg(any(
    feature = "acacia-particles2d",
    feature = "acacia-particles3d",
    feature = "acacia-rendering3d"
))]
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

#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
const EFFECT_TOML: &str = r#"
type = "acacia.vfx.particleeffect"
schema = 1

[lifecycle]
max_particles = 128

[emission]
rate_over_time = 5.0

[initial]
speed = { mode = "Range", min = 1.0, max = 2.0 }
lifetime = { mode = "Range", min = 0.5, max = 1.0 }

[[modifiers]]
type = "Gravity"
acceleration = [0.0, -9.8, 0.0]

[[modifiers]]
type = "LinearDrag"
drag = 0.1
"#;

#[cfg(any(
    feature = "acacia-particles2d",
    feature = "acacia-particles3d",
    feature = "acacia-rendering3d"
))]
fn bake_acaciadata(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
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

    // Shared graph resolves contribute seven variants; sprites contribute four.
    assert_eq!(library.len(), 11);
    assert_eq!(
        names,
        std::collections::BTreeSet::from(["depth_resolve", "packed_color_resolve", "sprite"])
    );
}

/// The backend ids of each package a Linux build of a 2D project of `kind`
/// bakes, in library order.
fn baked_linux_backend_ids(kind: &str) -> Vec<Vec<u64>> {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "shader-backend-test"
kind = "{kind}"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering2d"]
"#
        ),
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
    library
        .iter()
        .map(|(_, package)| {
            package
                .artifacts()
                .iter()
                .map(|artifact| artifact.artifact.backend.get())
                .collect()
        })
        .collect()
}

#[test]
fn desktop_tools_bake_one_more_backend_than_players() {
    let player = baked_linux_backend_ids("runtime");
    let tool = baked_linux_backend_ids("tool");

    let native = player[0][0];
    assert!(player.iter().all(|backends| backends == &[native]));
    assert_eq!(tool.len(), player.len());
    let wgpu = tool[0]
        .iter()
        .copied()
        .find(|&backend| backend != native)
        .expect("a tool bakes the wgpu alternative");
    for backends in &tool {
        let mut backends = backends.clone();
        backends.sort_unstable();
        let mut expected = vec![native, wgpu];
        expected.sort_unstable();
        assert_eq!(backends, expected);
    }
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
    assert_eq!(
        entry_names,
        std::collections::BTreeSet::from(["fs_main", "vs_main"])
    );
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

/// Pack a project holding one particle-effect document baked from `toml`.
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn pack_particle_effect(
    project_dir: &std::path::Path,
    toml: &str,
) -> Result<shader_validation::ShaderBuildOutput, CliError> {
    write_shader_test_manifest(project_dir);
    let id = AssetId::new();
    let imported = bake_acaciadata(toml);
    assert_eq!(&imported[..4], b"AVAL");
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "sparks.particle-source",
        &imported,
    );
    let registry_toml = format!(
        "schema = 1\n\n{}",
        registry_entry_with_type(
            id,
            "assets/effects/sparks.acaciadata",
            "acacia.vfx.particleeffect",
        )
    );
    write_project_registry(project_dir, &registry_toml);
    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    build_and_pack_content_groups(&ctx)
}

/// A packed particle-effect document is validated and adds no shader
/// variant: the particle kernels interpret every effect at runtime.
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
#[test]
fn pack_validates_binary_particle_effects_without_content_variants() {
    let dir = tempfile::tempdir().unwrap();
    let output = pack_particle_effect(dir.path(), EFFECT_TOML).unwrap();
    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("client shader library")).unwrap(),
    )
    .unwrap();
    let defines = ["MOD_DRAG".to_string(), "MOD_GRAVITY".to_string()]
        .into_iter()
        .collect();
    let key = acacia_shader::VariantKey::new("vfx_particle_sim", defines);
    assert!(library.package(&key).is_err(), "no effect-derived variant");
}

/// A packed particle effect with an authoring error fails the build, naming
/// the asset.
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
#[test]
fn pack_fails_on_an_invalid_particle_effect() {
    let dir = tempfile::tempdir().unwrap();
    let error = pack_particle_effect(
        dir.path(),
        r#"
type = "acacia.vfx.particleeffect"
schema = 1

[initial]
speed = { mode = "Binding", parameter = "missing" }
"#,
    )
    .expect_err("a binding to an undeclared parameter fails the build");
    let message = error.to_string();
    assert!(message.contains("sparks.acaciadata"), "{message}");
    assert!(message.contains("missing"), "{message}");
}

#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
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
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
#[test]
fn pack_fails_on_invalid_particle_effect_import_output() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    let imported =
        bake_acaciadata("type = \"acacia.vfx.particleeffect\"\nschema = 1\n[emission]\nrate_over_time = \"not a number\"\n");
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "bad.particle-source",
        &imported,
    );
    let registry_toml = format!(
        "schema = 1\n\n{}",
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
