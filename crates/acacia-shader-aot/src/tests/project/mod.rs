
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
fn particle_sim_base_and_universe_variants_validate() {
    compose_particle_sim_variant(&BTreeSet::new()).expect("base variant");

    let universe: BTreeSet<String> = acacia_vfx::shader_registry::PARTICLE_SIM_DEFINE_UNIVERSE
        .iter()
        .map(|d| (*d).to_string())
        .collect();
    compose_particle_sim_variant(&universe).expect("all-modifiers variant");
}

#[test]
fn particle_sim_arbitrary_subset_validates() {
    let defines: BTreeSet<String> = ["MOD_GRAVITY", "MOD_DRAG", "MOD_NOISE"]
        .iter()
        .map(|d| (*d).to_string())
        .collect();
    compose_particle_sim_variant(&defines).expect("content-driven subset");
}

#[test]
fn particle_sim_rejects_unknown_define() {
    let defines: BTreeSet<String> = std::iter::once("MOD_DOES_NOT_EXIST".to_string()).collect();
    let err = compose_particle_sim_variant(&defines).expect_err("unknown define must fail");
    assert!(err.contains("MOD_DOES_NOT_EXIST"), "{err}");
    assert!(err.contains("known defines"), "{err}");
}

#[test]
fn particle_effect_derives_and_validates_defines() {
    let effect = acacia_vfx::ParticleEffect {
        modifiers: vec![acacia_vfx::ModifierDesc::LinearDrag { drag: 0.1 }],
        ..Default::default()
    };
    let variant = compose_particle_effect_variant(&effect).expect("effect should validate");
    assert_eq!(
        variant.defines,
        std::iter::once("MOD_DRAG".to_string()).collect::<BTreeSet<_>>()
    );
}
