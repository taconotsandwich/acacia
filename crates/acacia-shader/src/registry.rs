use std::collections::BTreeSet;
use std::fmt;

use xxhash_rust::xxh3::xxh3_64;

use crate::preprocessor::preprocess;
use crate::source_provider::InMemorySourceProvider;

/// A statically describable family of shader variants: one root WGSL module,
/// the sources it may `#import`, and every define set it is composed with.
///
/// A plain static WGSL module (no imports, no defines) is represented as
/// `includes: &[]` and `define_sets: &[&[]]`.
#[derive(Debug, Clone, Copy)]
pub struct ShaderVariantSet {
    /// Human-readable identifier used in diagnostics.
    pub name: &'static str,
    /// Canonical path of the root module; import resolution is relative to it.
    pub root_path: &'static str,
    /// WGSL source text of the root module.
    pub root_source: &'static str,
    /// `(canonical path, source)` pairs reachable via `#import` from the root.
    pub includes: &'static [(&'static str, &'static str)],
    /// Each entry is one define set to compose and validate.
    pub define_sets: &'static [&'static [&'static str]],
}

/// One successfully composed and validated variant of a [`ShaderVariantSet`].
#[derive(Debug, Clone)]
pub struct ComposedVariant {
    pub set_name: String,
    pub defines: BTreeSet<String>,
    /// The fully preprocessed WGSL (imports resolved, defines applied).
    pub wgsl: String,
    /// Content hash over `(wgsl, defines)`; matches the runtime variant cache scheme.
    pub content_key: u64,
}

/// A composition or validation failure for one variant of a set.
#[derive(Debug, Clone)]
pub struct VariantValidationError {
    pub set_name: String,
    pub defines: BTreeSet<String>,
    /// Diagnostic text; naga spans are rewritten to original `[file:line]`
    /// locations via the preprocessor source map where possible.
    pub message: String,
}

impl fmt::Display for VariantValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let defines: Vec<&str> = self.defines.iter().map(|s| s.as_str()).collect();
        write!(
            f,
            "shader variant '{}' [{}] failed:\n{}",
            self.set_name,
            defines.join(","),
            self.message
        )
    }
}

impl std::error::Error for VariantValidationError {}

/// Content hash over composed WGSL plus its sorted define set. This is the
/// exact scheme the runtime [`crate::ShaderVariantCache`] keys entries with,
/// so AOT-staged variants and runtime lookups agree on identity.
pub fn content_key(composed_wgsl: &str, defines: &BTreeSet<String>) -> u64 {
    let mut data = composed_wgsl.to_string();
    data.push('\0');
    for d in defines {
        data.push_str(d);
        data.push('\0');
    }
    xxh3_64(data.as_bytes())
}

/// Parse and fully validate composed WGSL with the same flags and
/// capabilities the runtime variant cache uses. On failure returns the naga
/// diagnostic rendered as text (spans refer to composed-output lines; callers
/// holding a [`crate::SourceMap`] should rewrite them).
pub fn validate_composed_wgsl(wgsl: &str) -> Result<(), String> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| e.emit_to_string(wgsl))?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    validator
        .validate(&module)
        .map(|_| ())
        .map_err(|e| e.emit_to_string(wgsl))
}

/// Compose and validate one requested define set from `set`.
pub fn compose_variant(
    set: &ShaderVariantSet,
    defines: &BTreeSet<String>,
) -> Result<ComposedVariant, VariantValidationError> {
    let mut provider = InMemorySourceProvider::new();
    for (path, source) in set.includes {
        provider.insert(*path, *source);
    }

    let output =
        preprocess(set.root_path, set.root_source, defines, &provider).map_err(|error| {
            VariantValidationError {
                set_name: set.name.to_string(),
                defines: defines.clone(),
                message: error.to_string(),
            }
        })?;
    if let Err(diagnostic) = validate_composed_wgsl(&output.wgsl) {
        return Err(VariantValidationError {
            set_name: set.name.to_string(),
            defines: defines.clone(),
            message: output.source_map.rewrite_error(&diagnostic),
        });
    }

    Ok(ComposedVariant {
        set_name: set.name.to_string(),
        defines: defines.clone(),
        content_key: content_key(&output.wgsl, defines),
        wgsl: output.wgsl,
    })
}

/// Compose and validate every define set of `set`. Returns the composed WGSL
/// and content key per variant, or the first failure with its diagnostics
/// rewritten to original source locations.
pub fn validate_variant_set(
    set: &ShaderVariantSet,
) -> Result<Vec<ComposedVariant>, VariantValidationError> {
    let mut composed = Vec::with_capacity(set.define_sets.len());
    for define_set in set.define_sets {
        let defines: BTreeSet<String> = define_set.iter().map(|d| (*d).to_string()).collect();
        composed.push(compose_variant(set, &defines)?);
    }

    Ok(composed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATIC_WGSL: &str = r#"@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    return vec4<f32>(pos[idx], 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 1.0, 1.0);
}
"#;

    const COMMON_WGSL: &str = r#"fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}
"#;

    const LIT_ROOT_WGSL: &str = r#"#import "common.wgsl"

@fragment
fn fs_main() -> @location(0) vec4<f32> {
#ifdef GRAYSCALE
    let l = luminance(vec3<f32>(1.0, 0.5, 0.25));
    return vec4<f32>(l, l, l, 1.0);
#else
    return vec4<f32>(1.0, 0.5, 0.25, 1.0);
#endif
}
"#;

    fn defines(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|d| (*d).to_string()).collect()
    }

    #[test]
    fn multi_variant_set_passes() {
        let set = ShaderVariantSet {
            name: "lit",
            root_path: "lit.wgsl",
            root_source: LIT_ROOT_WGSL,
            includes: &[("common.wgsl", COMMON_WGSL)],
            define_sets: &[&[], &["GRAYSCALE"]],
        };

        let variants = validate_variant_set(&set).expect("both variants should validate");
        assert_eq!(variants.len(), 2);

        let plain = &variants[0];
        assert_eq!(plain.set_name, "lit");
        assert!(plain.defines.is_empty());
        assert!(plain
            .wgsl
            .contains("return vec4<f32>(1.0, 0.5, 0.25, 1.0);"));
        assert!(!plain.wgsl.contains("luminance(vec3<f32>"));

        let gray = &variants[1];
        assert_eq!(gray.defines, defines(&["GRAYSCALE"]));
        assert!(gray.wgsl.contains("let l = luminance"));
        assert!(!gray.wgsl.contains("return vec4<f32>(1.0, 0.5, 0.25, 1.0);"));

        assert_ne!(plain.content_key, gray.content_key);
    }

    #[test]
    fn static_module_representation() {
        let set = ShaderVariantSet {
            name: "fullscreen",
            root_path: "fullscreen.wgsl",
            root_source: STATIC_WGSL,
            includes: &[],
            define_sets: &[&[]],
        };

        let variants = validate_variant_set(&set).expect("static module should validate");
        assert_eq!(variants.len(), 1);
        assert!(variants[0].defines.is_empty());
        assert_eq!(variants[0].wgsl, STATIC_WGSL);
        assert_eq!(
            variants[0].content_key,
            content_key(STATIC_WGSL, &BTreeSet::new())
        );
    }

    #[test]
    fn syntax_error_reports_variant_and_span() {
        let set = ShaderVariantSet {
            name: "broken_syntax",
            root_path: "broken.wgsl",
            root_source: "fn oops( -> f32 {\n    return 1.0;\n}\n",
            includes: &[],
            define_sets: &[&[]],
        };

        let err = validate_variant_set(&set).expect_err("syntax error must fail");
        assert_eq!(err.set_name, "broken_syntax");
        assert!(err.defines.is_empty());
        assert!(
            err.message.contains("[broken.wgsl:1]"),
            "expected span rewritten to [broken.wgsl:1] in:\n{}",
            err.message
        );
    }

    #[test]
    fn syntax_error_maps_into_include() {
        let set = ShaderVariantSet {
            name: "broken_include",
            root_path: "root.wgsl",
            root_source: "#import \"bad_common.wgsl\"\nfn ok() -> f32 { return 1.0; }\n",
            includes: &[(
                "bad_common.wgsl",
                "fn fine() -> f32 { return 2.0; }\nfn bad( -> f32 {}\n",
            )],
            define_sets: &[&[]],
        };

        let err = validate_variant_set(&set).expect_err("include syntax error must fail");
        assert_eq!(err.set_name, "broken_include");
        assert!(
            err.message.contains("[bad_common.wgsl:2]"),
            "expected span rewritten to [bad_common.wgsl:2] in:\n{}",
            err.message
        );
    }

    #[test]
    fn validation_error_reports_variant_and_span() {
        // Parses fine; fails naga validation (runtime-sized array in uniform space).
        let set = ShaderVariantSet {
            name: "broken_types",
            root_path: "types.wgsl",
            root_source: "@group(0) @binding(0) var<uniform> data: array<f32>;\n",
            includes: &[],
            define_sets: &[&["UNUSED_FLAG"]],
        };

        let err = validate_variant_set(&set).expect_err("validation error must fail");
        assert_eq!(err.set_name, "broken_types");
        assert_eq!(err.defines, defines(&["UNUSED_FLAG"]));
        assert!(
            err.message.contains("[types.wgsl:1]"),
            "expected span rewritten to [types.wgsl:1] in:\n{}",
            err.message
        );
    }

    #[test]
    fn preprocess_error_reports_variant() {
        let set = ShaderVariantSet {
            name: "missing_import",
            root_path: "root.wgsl",
            root_source: "#import \"nope.wgsl\"\n",
            includes: &[],
            define_sets: &[&[]],
        };

        let err = validate_variant_set(&set).expect_err("missing import must fail");
        assert_eq!(err.set_name, "missing_import");
        assert!(
            err.message.contains("nope.wgsl"),
            "expected missing path in:\n{}",
            err.message
        );
    }

    #[test]
    fn content_key_is_define_sensitive_and_stable() {
        let wgsl = "fn f() -> f32 { return 1.0; }\n";
        let none = BTreeSet::new();
        assert_eq!(content_key(wgsl, &none), content_key(wgsl, &none));
        assert_ne!(
            content_key(wgsl, &none),
            content_key(wgsl, &defines(&["A"]))
        );
        assert_ne!(
            content_key(wgsl, &defines(&["A"])),
            content_key(wgsl, &defines(&["B"]))
        );
    }
}
