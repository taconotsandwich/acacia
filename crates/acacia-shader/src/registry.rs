use std::collections::BTreeSet;

use xxhash_rust::xxh3::xxh3_64;

use crate::preprocessor::preprocess;
use crate::source_provider::InMemorySourceProvider;

/// A statically describable family of shader variants: one root WGSL module,
/// the sources it may `#import`, and every define set it is composed with.
///
/// A plain static WGSL module (no imports, no defines) is represented as
/// `includes: &[]` and `define_sets: &[&[]]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
#[derive(Debug, Clone, thiserror::Error)]
#[error(
    "shader variant '{set_name}' [{}] failed:\n{message}",
    .defines.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",")
)]
pub struct VariantValidationError {
    pub set_name: String,
    pub defines: BTreeSet<String>,
    /// Diagnostic text; naga spans are rewritten to original `[file:line]`
    /// locations via the preprocessor source map where possible.
    pub message: String,
}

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

/// Error returned when parsing or validating composed WGSL with naga.
#[derive(Debug, thiserror::Error)]
pub enum WgslValidationError {
    #[error("{diagnostic}")]
    Parse {
        diagnostic: String,
        #[source]
        source: Box<naga::front::wgsl::ParseError>,
    },
    #[error("{diagnostic}")]
    Validate {
        diagnostic: String,
        #[source]
        source: Box<naga::WithSpan<naga::valid::ValidationError>>,
    },
}

impl WgslValidationError {
    /// The naga diagnostic rendered against the composed WGSL source.
    #[must_use]
    pub fn diagnostic(&self) -> &str {
        match self {
            Self::Parse { diagnostic, .. } | Self::Validate { diagnostic, .. } => diagnostic,
        }
    }
}

/// Parse and fully validate composed WGSL with the same flags and
/// capabilities the runtime variant cache uses. On failure returns the naga
/// diagnostic alongside its source error (spans refer to composed-output lines;
/// callers holding a [`crate::SourceMap`] should rewrite them).
pub fn validate_composed_wgsl(wgsl: &str) -> Result<(), WgslValidationError> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|error| WgslValidationError::Parse {
        diagnostic: error.emit_to_string(wgsl),
        source: Box::new(error),
    })?;
    let mut validator =
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
    validator
        .validate(&module)
        .map(|_| ())
        .map_err(|error| WgslValidationError::Validate {
            diagnostic: error.emit_to_string(wgsl),
            source: Box::new(error),
        })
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
        preprocess(set.root_path, set.root_source, defines, &provider).map_err(|error| VariantValidationError {
            set_name: set.name.to_string(),
            defines: defines.clone(),
            message: error.to_string(),
        })?;
    if let Err(error) = validate_composed_wgsl(&output.wgsl) {
        return Err(VariantValidationError {
            set_name: set.name.to_string(),
            defines: defines.clone(),
            message: output.source_map.rewrite_error(error.diagnostic()),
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
pub fn validate_variant_set(set: &ShaderVariantSet) -> Result<Vec<ComposedVariant>, VariantValidationError> {
    let mut composed = Vec::with_capacity(set.define_sets.len());
    for define_set in set.define_sets {
        let defines: BTreeSet<String> = define_set.iter().map(|d| (*d).to_string()).collect();
        composed.push(compose_variant(set, &defines)?);
    }

    Ok(composed)
}

/// Caller-owned pass sources and variant rules for a project surface provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceShaderContract {
    /// Trusted built-in composition, including every reachable engine source.
    pub trusted: ShaderVariantSet,
    /// Engine imports placed before the provider, relative to the engine namespace.
    pub root_imports: &'static [&'static str],
    /// Shared pass import placed after the provider.
    pub pass_import: &'static str,
    /// Variants permitted for authored providers, excluding bindless.
    pub define_sets: &'static [&'static [&'static str]],
    /// Engine families whose flags providers cannot redefine.
    pub reserved_variants: &'static [ShaderVariantSet],
}

#[cfg(test)]
#[path = "tests/registry/mod.rs"]
mod tests;
