//! Pack-time validation of project-side shader content: `.wgsl` assets and
//! the effect-derived vfx `particle_sim` define sets.

use std::collections::{BTreeMap, BTreeSet};

use acacia_shader::{
    content_key, preprocess, validate_composed_wgsl, ComposedVariant, InMemorySourceProvider,
    ShaderError,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectShaderSource {
    pub library_key: String,
    pub virtual_path: String,
    pub source: String,
}

pub fn compose_project_shader(
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
) -> Result<ComposedVariant, String> {
    let mut provider = InMemorySourceProvider::new();
    for (path, text) in imports {
        provider.insert(path.clone(), text.clone());
    }
    let defines = BTreeSet::new();
    let output =
        preprocess(&shader.virtual_path, &shader.source, &defines, &provider).map_err(|error| {
            match error {
                ShaderError::ImportNotFound { path } => format!(
                    "shader '{}': #import \"{path}\" does not name a project .wgsl asset",
                    shader.virtual_path
                ),
                other => format!("shader '{}': {other}", shader.virtual_path),
            }
        })?;
    validate_composed_wgsl(&output.wgsl).map_err(|diagnostic| {
        format!(
            "shader '{}':\n{}",
            shader.virtual_path,
            output.source_map.rewrite_error(&diagnostic)
        )
    })?;
    Ok(ComposedVariant {
        set_name: shader.library_key.clone(),
        content_key: content_key(&output.wgsl, &defines),
        defines,
        wgsl: output.wgsl,
    })
}

/// Validate one project `.wgsl` asset as it will be packed.
///
/// `virtual_path` is the asset's canonical project-relative path (it names
/// the file in diagnostics and anchors relative `#import` resolution).
/// `imports` maps the canonical paths of the project's OTHER packed `.wgsl`
/// assets to their source text: `#import` directives resolve against it with
/// the same relative-path rules the engine preprocessor uses everywhere
/// else. An import that does not name a packed `.wgsl` asset is an error —
/// packed shaders cannot import sources that will not exist at runtime.
///
/// Errors carry naga diagnostics rewritten to original `[file:line]` spans.
pub fn validate_wgsl_source(
    virtual_path: &str,
    source: &str,
    imports: &BTreeMap<String, String>,
) -> Result<(), String> {
    compose_project_shader(
        &ProjectShaderSource {
            library_key: virtual_path.to_string(),
            virtual_path: virtual_path.to_string(),
            source: source.to_string(),
        },
        imports,
    )
    .map(|_| ())
}

/// Compose the exact vfx `particle_sim` variant requested by packed content.
///
/// Rejects defines outside the `MOD_*` universe up front: an unknown define
/// would silently compose to the base variant (its `#ifdef` never matches),
/// masking a corrupt or stale effect asset.
pub fn compose_particle_sim_variant(defines: &BTreeSet<String>) -> Result<ComposedVariant, String> {
    for define in defines {
        if !acacia_vfx::shader_registry::PARTICLE_SIM_DEFINE_UNIVERSE.contains(&define.as_str()) {
            return Err(format!(
                "unknown particle_sim define '{define}'; known defines: {}",
                acacia_vfx::shader_registry::PARTICLE_SIM_DEFINE_UNIVERSE.join(", ")
            ));
        }
    }

    acacia_shader::compose_variant(&acacia_vfx::shader_registry::PARTICLE_SIM, defines)
        .map_err(|error| error.to_string())
}

/// Parse a particle-effect document and compose the exact build-time shader
/// variant derived from its modifiers.
///
/// The `type = "..."` envelope line is ignored by serde, matching the
/// runtime `ParticleEffectLoader`.
pub fn compose_particle_effect_variant(text: &str) -> Result<ComposedVariant, String> {
    let effect: acacia_vfx::ParticleEffect =
        toml::from_str(text).map_err(|e| format!("failed to parse particle effect: {e}"))?;
    let key = acacia_vfx::ParticleVariantKey::from_modifiers(&effect.modifiers);
    compose_particle_sim_variant(key.defines())
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn particle_effect_toml_derives_and_validates_defines() {
        let variant =
            compose_particle_effect_variant(EFFECT_TOML).expect("gravity effect should validate");
        assert_eq!(
            variant.defines,
            std::iter::once("MOD_GRAVITY".to_string()).collect::<BTreeSet<_>>()
        );
    }

    #[test]
    fn particle_effect_toml_parse_failure_is_reported() {
        let err = compose_particle_effect_variant("spawn_rate = \"not a number\"")
            .expect_err("bad document must fail");
        assert!(err.contains("failed to parse particle effect"), "{err}");
    }
}
