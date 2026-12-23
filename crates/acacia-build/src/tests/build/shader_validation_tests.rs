// Build-time shader compilation and packed particle-effect validation.

/// Minimal manifest with no labels or content groups: every asset lands in
/// the default group, which the shader-validation hook must still cover.
#[cfg(feature = "acacia-compute")]
fn write_shader_test_manifest(project_dir: &std::path::Path) {
    write_shader_test_manifest_with(project_dir, &["acacia-compute"]);
}

#[cfg(feature = "acacia-compute")]
fn write_shader_test_manifest_with(project_dir: &std::path::Path, packages: &[&str]) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "shader-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = {packages:?}
"#
        ),
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    ensure_import_target(project_dir, &test_target());
}

/// The packages of a project with a particle effect: compute, and a particle
/// package this crate is built with, since an effect belongs to those.
#[cfg(all(
    feature = "acacia-compute",
    any(feature = "acacia-particles2d", feature = "acacia-particles3d")
))]
const PARTICLE_PACKAGES: &[&str] = &[
    "acacia-compute",
    if cfg!(feature = "acacia-particles2d") {
        "acacia-particles2d"
    } else {
        "acacia-particles3d"
    },
];

/// One `[[assets]]` registry block with an explicit type name, for asset
/// kinds whose canonical type is stamped at import time (particle effects)
/// rather than derived from the path.
#[cfg(all(
    feature = "acacia-compute",
    any(feature = "acacia-particles2d", feature = "acacia-particles3d")
))]
fn registry_entry_with_type(id: AssetId, path: &str, type_name: &str) -> String {
    format!(
        "[[assets]]\nid = \"{id}\"\npath = \"{path}\"\nkey = \"project://{path}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"acaciadata\"\n\n[assets.importer.settings]\n\n",
    )
}

const CLEAN_WGSL: &str =
    "@compute @workgroup_size(8, 4, 1)\nfn main(@builtin(global_invocation_id) id: vec3<u32>) {\n    _ = id;\n}\n";

#[cfg(all(
    feature = "acacia-compute",
    any(feature = "acacia-particles2d", feature = "acacia-particles3d")
))]
const EFFECT_TOML: &str = r#"
type = "acacia.vfx.particleeffect"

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

#[cfg(all(
    feature = "acacia-compute",
    any(feature = "acacia-particles2d", feature = "acacia-particles3d")
))]
fn bake_acaciadata(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

/// The engine corpus gate itself: every registry variant composes and
/// naga-validates. This is the exact call `cmd_build` makes once per build.
#[test]
fn engine_shader_corpus_step_passes() {
    step_validate_engine_shaders().expect("engine shader corpus must validate");
}

#[cfg(feature = "acacia-rendering2d")]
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

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let output = step_build_shader_library(&ctx).unwrap();
    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("2D player shader library")).unwrap(),
    )
    .unwrap();
    let names = library
        .iter()
        .map(|(key, _)| key.shader.as_str())
        .collect::<std::collections::BTreeSet<_>>();

    assert_eq!(
        names,
        std::collections::BTreeSet::from([
            "color_matrix",
            "depth_resolve",
            "gizmo_line",
            "gizmo_marker",
            "gizmo_solid",
            "keyed_sort",
            "packed_color_resolve",
            "selection_outline",
            "separable_blur",
            "shadow",
            "sprite",
            "sprite_cull",
            "world_text",
        ])
    );
}

/// The backend ids of each package a Linux build of a 2D project of `kind`
/// bakes, in library order.
#[cfg(feature = "acacia-rendering2d")]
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

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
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
                .map(|artifact| artifact.artifact.backend.value())
                .collect()
        })
        .collect()
}

#[cfg(feature = "acacia-rendering2d")]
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
#[cfg(feature = "acacia-compute")]
#[test]
fn pack_replaces_project_wgsl_with_baked_shader_asset() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);
    std::fs::create_dir_all(project_dir.join("assets/shaders")).unwrap();
    std::fs::write(project_dir.join("assets/shaders/tint.wgsl"), CLEAN_WGSL).unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();
    let id = acacia_asset::ProjectImportStore::open(project_dir)
        .unwrap()
        .registry()
        .lookup_by_path("assets/shaders/tint.wgsl")
        .unwrap()
        .id();

    let output = build_and_pack_content_groups(&ctx).unwrap();

    let (_, payload) = read_group_asset(&ctx.paths.product_dir().join("data/groups/default.group"), id);
    assert_eq!(&payload[..4], b"ACSA");
    assert!(!payload
        .windows(b"@compute".len())
        .any(|window| window == b"@compute"));

    let asset = acacia_shader::engine::decode_shader(&payload).unwrap();
    assert_eq!(acacia_shader::engine::shader_key(&asset).shader, format!("project://{id}"));
    let compute = acacia_shader::engine::shader_compute(&asset).expect("compute metadata must be baked");
    assert_eq!(compute.kernels()[0].name, "main");
    assert_eq!(compute.kernels()[0].workgroup_size, [8, 4, 1]);

    let library_path = output.library_path.expect("client build must emit library");
    let library =
        acacia_shader::ShaderLibrary::decode(&std::fs::read(library_path).unwrap()).unwrap();
    assert!(library.package(acacia_shader::engine::shader_key(&asset)).is_ok());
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
    std::fs::create_dir_all(project_dir.join("assets/shaders")).unwrap();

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
    std::fs::write(project_dir.join("assets/shaders/surface.wgsl"), source).unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();
    let id = acacia_asset::ProjectImportStore::open(project_dir)
        .unwrap()
        .registry()
        .lookup_by_path("assets/shaders/surface.wgsl")
        .unwrap()
        .id();

    let output = build_and_pack_content_groups(&ctx).unwrap();
    let (_, payload) = read_group_asset(&ctx.paths.product_dir().join("data/groups/default.group"), id);
    let asset = acacia_shader::engine::decode_shader(&payload).unwrap();
    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("client shader library")).unwrap(),
    )
    .unwrap();
    let package = library.package(acacia_shader::engine::shader_key(&asset)).unwrap();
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
    std::fs::create_dir_all(project_dir.join("assets/shaders")).unwrap();
    std::fs::write(project_dir.join("assets/shaders/compute.wgsl"), CLEAN_WGSL).unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let error = step_import(&ctx)
        .expect_err("compute shaders require the compute package")
        .to_string();
    assert!(error.contains("acacia-compute"), "{error}");
    assert!(error.contains("assets/shaders/compute.wgsl"), "{error}");
}

/// A broken imported `.wgsl` asset fails import/Stage 2 with a diagnostic that
/// names the asset file and carries the rewritten `[file:line]` span.
#[cfg(feature = "acacia-compute")]
#[test]
fn pack_fails_on_broken_wgsl_asset() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);
    std::fs::create_dir_all(project_dir.join("assets/shaders")).unwrap();
    std::fs::write(
        project_dir.join("assets/shaders/broken.wgsl"),
        b"fn oops( -> f32 {\n    return 1.0;\n}\n",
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
    let err = step_import(&ctx)
        .expect_err("broken shader must fail the build's import step")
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
    std::fs::create_dir_all(project_dir.join("assets/shaders")).unwrap();
    std::fs::write(
        project_dir.join("assets/shaders/gray.wgsl"),
        b"#import \"common.wgsl\"\n@fragment\nfn fs_main() -> @location(0) vec4<f32> {\n    let l = luminance(vec3<f32>(1.0, 0.5, 0.25));\n    return vec4<f32>(l, l, l, 1.0);\n}\n",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/shaders/common.wgsl"),
        b"fn luminance(c: vec3<f32>) -> f32 {\n    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));\n}\n",
    )
    .unwrap();

    let initial_ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&initial_ctx).unwrap();
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let id_root = store
        .registry()
        .lookup_by_path("assets/shaders/gray.wgsl")
        .unwrap()
        .id();
    let id_common = store
        .registry()
        .lookup_by_path("assets/shaders/common.wgsl")
        .unwrap()
        .id();
    drop(store);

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

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    build_and_pack_content_groups(&ctx).unwrap();

    let fx_path = ctx.paths.product_dir().join("data/groups/fx.group");
    let (ids, payload) = read_group_asset(&fx_path, id_root);
    assert_eq!(ids, vec![id_root]);
    assert_eq!(&payload[..4], b"ACSA");
    assert!(!ctx.paths.product_dir().join("data/groups/default.group").exists());

    step_generate_catalog(&ctx).unwrap();
    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap())
            .unwrap();
    assert!(catalog.resolve_id(id_root).is_some());
    assert!(catalog.resolve_id(id_common).is_none());
}

/// An `#import` that names no project `.wgsl` build input is a hard failure.
#[cfg(feature = "acacia-compute")]
#[test]
fn pack_fails_on_unresolved_wgsl_import() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);
    std::fs::create_dir_all(project_dir.join("assets/shaders")).unwrap();
    std::fs::write(
        project_dir.join("assets/shaders/root.wgsl"),
        b"#import \"nope.wgsl\"\n",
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
    let err = step_import(&ctx)
        .expect_err("unresolved import must fail the build's import step")
        .to_string();

    assert!(
        err.contains("does not name a project .wgsl asset"),
        "expected project-asset guidance in:\n{err}"
    );
    assert!(err.contains("assets/shaders/root.wgsl"), "{err}");
}

/// Pack a project holding one particle-effect document baked from `toml`.
#[cfg(all(
    feature = "acacia-compute",
    any(feature = "acacia-particles2d", feature = "acacia-particles3d")
))]
fn pack_particle_effect(
    project_dir: &std::path::Path,
    toml: &str,
) -> Result<shader_validation::ShaderBuildOutput, BuildError> {
    write_shader_test_manifest_with(project_dir, PARTICLE_PACKAGES);
    let id = AssetId::new();
    let imported = bake_acaciadata(&format!("schema = {}\n{toml}", acacia_vfx::CURRENT_SCHEMA));
    assert_eq!(&imported[..4], b"AVAL");
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "sparks.particle-source",
        &imported,
    );
    let registry_toml = format!(
        "schema = {FIXTURE_REGISTRY_SCHEMA}\n\n{}",
        registry_entry_with_type(
            id,
            "assets/effects/sparks.acaciadata",
            "acacia.vfx.particleeffect",
        )
    );
    write_project_registry(project_dir, &registry_toml);
    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    build_and_pack_content_groups(&ctx)
}

/// A packed particle-effect document is validated and adds no shader
/// variant: the particle kernels interpret every effect at runtime.
#[cfg(all(
    feature = "acacia-compute",
    any(feature = "acacia-particles2d", feature = "acacia-particles3d")
))]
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
#[cfg(all(
    feature = "acacia-compute",
    any(feature = "acacia-particles2d", feature = "acacia-particles3d")
))]
#[test]
fn pack_fails_on_an_invalid_particle_effect() {
    let dir = tempfile::tempdir().unwrap();
    let error = pack_particle_effect(
        dir.path(),
        r#"
type = "acacia.vfx.particleeffect"

[initial]
speed = { mode = "Binding", parameter = "missing" }
"#,
    )
    .expect_err("a binding to an undeclared parameter fails the build");
    let BuildError::ContentGroups(inner) = error else {
        panic!("expected ContentGroups error, got: {error:?}");
    };
    let crate::error::ContentGroupBuildError::InvalidParticleEffect { path, errors, .. } = *inner else {
        panic!("expected InvalidParticleEffect, got: {inner:?}");
    };
    assert_eq!(path, "assets/effects/sparks.acaciadata");
    assert!(
        errors.iter().any(|entry| entry.contains("missing")),
        "expected missing parameter in errors: {errors:?}"
    );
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
#[cfg(all(
    feature = "acacia-compute",
    any(feature = "acacia-particles2d", feature = "acacia-particles3d")
))]
#[test]
fn pack_fails_on_invalid_particle_effect_import_output() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest_with(project_dir, PARTICLE_PACKAGES);

    let id = AssetId::new();
    let imported = bake_acaciadata(&format!(
        "type = \"acacia.vfx.particleeffect\"\nschema = {}\n[emission]\nrate_over_time = \"not a number\"\n",
        acacia_vfx::CURRENT_SCHEMA
    ));
    write_import_output(
        project_dir,
        &test_target(),
        id,
        "bad.particle-source",
        &imported,
    );
    let registry_toml = format!(
        "schema = {FIXTURE_REGISTRY_SCHEMA}\n\n{}",
        registry_entry_with_type(
            id,
            "assets/effects/bad.acaciadata",
            "acacia.vfx.particleeffect",
        )
    );
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let err = build_and_pack_content_groups(&ctx)
        .expect_err("unparseable effect must fail the pack step");
    assert!(
        matches!(
            err,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::DecodeParticleEffect { path, asset_id, .. }
                        if path == "assets/effects/bad.acaciadata" && *asset_id == id
                )
        ),
        "unexpected error: {err:?}"
    );
}
