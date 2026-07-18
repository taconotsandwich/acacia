// Pack-time shader validation: the engine corpus gate plus per-asset
// validation of packed `.wgsl` shaders and particle-effect documents wired
// into `step_pack_content_groups`.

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
enabled = []
"#,
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    std::fs::create_dir_all(project_dir.join(".acacia-cache")).unwrap();
}

/// One `[[assets]]` registry block with an explicit type name, for asset
/// kinds whose canonical type is stamped at import time (particle effects)
/// rather than derived from the path.
fn registry_entry_with_type(id: AssetId, path: &str, type_name: &str) -> String {
    format!(
        "[[assets]]\nid = \"{id}\"\npath = \"{path}\"\nkey = \"project://{path}\"\ntype_name = \"{type_name}\"\n\n",
    )
}

const CLEAN_WGSL: &str = "@fragment\nfn fs_main() -> @location(0) vec4<f32> {\n    return vec4<f32>(1.0, 0.0, 1.0, 1.0);\n}\n";

const EFFECT_TOML: &str = r#"
type = "acacia.particles.ParticleEffect"
spawn_rate = 5.0
speed_range = [1.0, 2.0]
lifetime_range = [0.5, 1.0]
max_particles = 128

[[modifiers]]
type = "Gravity"
acceleration = [0.0, -9.8, 0.0]
"#;

/// The engine corpus gate itself: every registry variant composes and
/// naga-validates. This is the exact call `cmd_build` makes once per build.
#[test]
fn engine_shader_corpus_step_passes() {
    step_validate_engine_shaders().expect("engine shader corpus must validate");
}

/// A clean packed `.wgsl` asset packs successfully.
#[test]
fn pack_validates_clean_wgsl_asset() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    std::fs::write(
        project_dir.join(format!(".acacia-cache/{id}.shader")),
        CLEAN_WGSL,
    )
    .unwrap();
    let registry_toml = write_registry_toml(&[(id, "shaders/tint.wgsl")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();

    assert!(ctx.build_dir.join("data/groups/default.group").exists());
}

/// A broken packed `.wgsl` asset fails the pack step with a diagnostic that
/// names the asset file and carries the rewritten `[file:line]` span.
#[test]
fn pack_fails_on_broken_wgsl_asset() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    std::fs::write(
        project_dir.join(format!(".acacia-cache/{id}.shader")),
        "fn oops( -> f32 {\n    return 1.0;\n}\n",
    )
    .unwrap();
    let registry_toml = write_registry_toml(&[(id, "shaders/broken.wgsl")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = step_pack_content_groups(&ctx)
        .expect_err("broken shader must fail the pack step")
        .to_string();

    assert!(
        err.contains("packed shader asset 'assets/shaders/broken.wgsl'"),
        "error must name the asset file:\n{err}"
    );
    assert!(
        err.contains("[assets/shaders/broken.wgsl:1]"),
        "error must carry the rewritten span:\n{err}"
    );
}

/// `#import` between two packed shaders resolves — including across group
/// boundaries (one shader in a labeled group, its import in the default
/// group), which is why validation runs after all groups are collected.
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
enabled = []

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
    std::fs::create_dir_all(project_dir.join(".acacia-cache")).unwrap();

    std::fs::write(
        project_dir.join(format!(".acacia-cache/{id_root}.shader")),
        "#import \"common.wgsl\"\n@fragment\nfn fs_main() -> @location(0) vec4<f32> {\n    let l = luminance(vec3<f32>(1.0, 0.5, 0.25));\n    return vec4<f32>(l, l, l, 1.0);\n}\n",
    )
    .unwrap();
    std::fs::write(
        project_dir.join(format!(".acacia-cache/{id_common}.shader")),
        "fn luminance(c: vec3<f32>) -> f32 {\n    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));\n}\n",
    )
    .unwrap();
    let registry_toml = write_registry_toml(&[
        (id_root, "shaders/gray.wgsl"),
        (id_common, "shaders/common.wgsl"),
    ]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();

    assert!(ctx.build_dir.join("data/groups/fx.group").exists());
    assert!(ctx.build_dir.join("data/groups/default.group").exists());
}

/// An `#import` that names no packed `.wgsl` asset is a hard pack failure:
/// that source cannot exist at runtime.
#[test]
fn pack_fails_on_unresolved_wgsl_import() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    std::fs::write(
        project_dir.join(format!(".acacia-cache/{id}.shader")),
        "#import \"nope.wgsl\"\n",
    )
    .unwrap();
    let registry_toml = write_registry_toml(&[(id, "shaders/root.wgsl")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = step_pack_content_groups(&ctx)
        .expect_err("unresolved import must fail the pack step")
        .to_string();

    assert!(
        err.contains("does not name a packed .wgsl asset"),
        "expected packed-asset guidance in:\n{err}"
    );
    assert!(err.contains("assets/shaders/root.wgsl"), "{err}");
}

/// A packed particle-effect document has its modifier-derived `particle_sim`
/// define set composed and validated at pack time.
#[test]
fn pack_validates_particle_effect_defines() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    std::fs::write(
        project_dir.join(format!(".acacia-cache/{id}.acaciadata")),
        EFFECT_TOML,
    )
    .unwrap();
    let registry_toml = format!(
        "schema = 1\n\n{}",
        registry_entry_with_type(
            id,
            "assets/effects/sparks.acaciadata",
            "acacia.particles.ParticleEffect",
        )
    );
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();

    assert!(ctx.build_dir.join("data/groups/default.group").exists());
}

/// An unparseable particle-effect document fails the pack step with a
/// diagnostic naming the asset file.
#[test]
fn pack_fails_on_unparseable_particle_effect() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);

    let id = AssetId::new();
    std::fs::write(
        project_dir.join(format!(".acacia-cache/{id}.acaciadata")),
        "spawn_rate = \"not a number\"\n",
    )
    .unwrap();
    let registry_toml = format!(
        "schema = 1\n\n{}",
        registry_entry_with_type(
            id,
            "assets/effects/bad.acaciadata",
            "acacia.particles.ParticleEffect",
        )
    );
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = step_pack_content_groups(&ctx)
        .expect_err("unparseable effect must fail the pack step")
        .to_string();

    assert!(
        err.contains("particle effect 'assets/effects/bad.acaciadata'"),
        "error must name the asset file:\n{err}"
    );
    assert!(err.contains("failed shader validation"), "{err}");
    assert!(err.contains("failed to parse particle effect"), "{err}");
}
