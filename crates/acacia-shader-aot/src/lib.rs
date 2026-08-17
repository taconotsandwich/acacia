//! Engine shader corpus aggregation for AOT composition and validation.
//!
//! Every engine crate with authored WGSL declares its full shader surface as a
//! static registry of [`ShaderVariantSet`]s. This crate pulls
//! all of those registries into one place — [`ENGINE_SHADER_REGISTRIES`] —
//! so build tooling can compose and naga-validate the entire engine shader
//! corpus without a GPU:
//!
//! * [`validate_engine_corpus`] — the whole-corpus build gate. Composes and
//!   validates every registered variant of every crate, aggregating ALL
//!   failures (it does not stop at the first broken set).
//! * [`validate_wgsl_source`] — pack-time validation of a project's `.wgsl`
//!   assets, with `#import` resolution against the project's other packed
//!   shader assets and diagnostics rewritten to original source spans.
//! * [`compose_particle_sim_variant`] / [`compose_particle_effect_variant`] —
//!   pack-time composition of the one content-driven variant family in the
//!   engine: the vfx `particle_sim` kernel, whose `MOD_*` define subset is
//!   derived per effect asset and inserted into the baked library.
//! * [`emit_corpus`] / [`write_artifact_tree`] — per-target AOT emission of
//!   the validated corpus (MSL source, SPIR-V words) and the staging
//!   primitive that lays artifacts out on disk for a later pack step.
//!
//! This is a build-tool library. It must never enter the shipped runtime
//! dependency graph; `tests/runtime_graph.rs` pins that invariant.

mod emit;
mod package;
mod project;
mod selection;

use std::collections::BTreeSet;
use std::fmt;

use acacia_shader::{validate_variant_set, ShaderVariantSet, VariantValidationError};

pub use acacia_shader::ComposedVariant;
pub use emit::{
    emit_corpus, emit_registries, write_artifact_tree, BindingArraySize, BindingType,
    EmissionError, EmissionFailure, EmissionReport, EmitTarget, EmittedArtifact, EmittedEntryPoint,
    EntryPointStage, ReflectedBinding, ReflectedEntryPoint, ReflectedGroup, StorageTextureAccess,
    TextureSampleType, TextureViewDimension, VariantReflection,
};
pub use package::{
    build_engine_shader_library, build_player_shader_library, build_shader_library,
    BuiltProjectShader, ShaderBackend, ShaderLibraryBuildError,
};
pub use project::{
    compose_particle_effect_variant, compose_particle_sim_variant, compose_project_shader,
    validate_wgsl_source, ProjectShaderSource,
};
pub use selection::player_shader_registries;

/// One crate's shader registry: `(crate name, its declared variant sets)`.
pub type CrateRegistry = (&'static str, &'static [ShaderVariantSet]);

/// Every engine shader variant registry, one entry per crate with authored
/// WGSL. This is the complete engine shader surface: all modules are
/// compiled into the binary and declared here; the only dynamic composition
/// is the vfx `particle_sim` kernel (see [`compose_particle_sim_variant`]).
pub const ENGINE_SHADER_REGISTRIES: &[CrateRegistry] = &[
    (
        "acacia-lighting2d",
        acacia_light2d::shader_registry::VARIANT_SETS,
    ),
    (
        "acacia-light3d",
        acacia_light3d::shader_registry::VARIANT_SETS,
    ),
    ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
    ("acacia-material", acacia_material::SHADER_VARIANT_SETS),
    ("acacia-post", acacia_post::shader_registry::VARIANT_SETS),
    (
        "acacia-render",
        acacia_render::shader_registry::VARIANT_SETS,
    ),
    ("acacia-render2d", acacia_render2d::RENDER2D_SHADER_VARIANTS),
    (
        "acacia-render3d",
        acacia_render3d::shader_registry::VARIANT_SETS,
    ),
    ("acacia-terrain3d", acacia_terrain::TERRAIN_SHADER_VARIANTS),
    ("acacia-tilemap", acacia_tilemap::TILEMAP_SHADER_VARIANTS),
    (
        "acacia-ui-paint",
        acacia_ui_paint::shader_registry::VARIANT_SETS,
    ),
    ("acacia-vfx", acacia_vfx::SHADER_VARIANT_SETS),
];

/// One successfully composed and validated variant, without the composed
/// WGSL text: just enough to identify it and key caches.
#[derive(Debug, Clone)]
pub struct VariantRecord {
    pub set_name: String,
    pub defines: BTreeSet<String>,
    /// Content hash over `(composed wgsl, defines)`; matches the runtime
    /// variant cache scheme (see [`acacia_shader::content_key`]).
    pub content_key: u64,
}

/// Per-crate slice of a [`CorpusReport`].
#[derive(Debug, Clone)]
pub struct CrateCorpusReport {
    pub crate_name: &'static str,
    /// Number of [`ShaderVariantSet`]s the crate registers.
    pub set_count: usize,
    /// Total composed variants across those sets.
    pub variant_count: usize,
    /// Every composed variant, in registry order.
    pub variants: Vec<VariantRecord>,
}

/// Successful whole-corpus validation: per-crate variant counts, the total
/// composed variant count, and every variant's content key.
#[derive(Debug, Clone)]
pub struct CorpusReport {
    pub crates: Vec<CrateCorpusReport>,
    pub total_sets: usize,
    pub total_variants: usize,
}

impl fmt::Display for CorpusReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} shader variant sets, {} composed variants across {} crates",
            self.total_sets,
            self.total_variants,
            self.crates.len()
        )
    }
}

/// One variant-set failure, attributed to the crate that registers the set.
#[derive(Debug)]
pub struct CorpusFailure {
    pub crate_name: &'static str,
    pub error: VariantValidationError,
}

impl fmt::Display for CorpusFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "crate '{}': {}", self.crate_name, self.error)
    }
}

/// Aggregated whole-corpus validation failure. Carries EVERY failing set so
/// one build-gate run reports the full damage, not just the first break.
#[derive(Debug)]
pub struct CorpusError {
    pub failures: Vec<CorpusFailure>,
}

impl fmt::Display for CorpusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "engine shader corpus validation failed ({} variant set(s)):",
            self.failures.len()
        )?;
        for failure in &self.failures {
            writeln!(f, "  {failure}")?;
        }
        Ok(())
    }
}

impl std::error::Error for CorpusError {}

/// Compose and validate every registered variant of every engine crate.
///
/// This is the pack-time build gate: a failure here means an engine shader
/// that cannot compile on any device, so callers should fail the build with
/// the aggregated report.
pub fn validate_engine_corpus() -> Result<CorpusReport, CorpusError> {
    validate_registries(ENGINE_SHADER_REGISTRIES)
}

/// [`validate_engine_corpus`] over an explicit registry list. Failures are
/// aggregated across sets and crates rather than stopping at the first one
/// (within one set, composition stops at that set's first broken variant).
pub fn validate_registries(registries: &[CrateRegistry]) -> Result<CorpusReport, CorpusError> {
    let mut crates = Vec::with_capacity(registries.len());
    let mut failures = Vec::new();
    let mut total_sets = 0;
    let mut total_variants = 0;

    for (crate_name, sets) in registries {
        let mut variants = Vec::new();
        for set in *sets {
            match validate_variant_set(set) {
                Ok(composed) => {
                    variants.extend(composed.into_iter().map(|v| VariantRecord {
                        set_name: v.set_name,
                        defines: v.defines,
                        content_key: v.content_key,
                    }));
                }
                Err(error) => failures.push(CorpusFailure { crate_name, error }),
            }
        }
        total_sets += sets.len();
        total_variants += variants.len();
        crates.push(CrateCorpusReport {
            crate_name,
            set_count: sets.len(),
            variant_count: variants.len(),
            variants,
        });
    }

    if failures.is_empty() {
        Ok(CorpusReport {
            crates,
            total_sets,
            total_variants,
        })
    } else {
        Err(CorpusError { failures })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keystone test: the real engine registries compose and fully
    /// naga-validate, and the report's bookkeeping is consistent.
    #[test]
    fn engine_corpus_validates() {
        let report = validate_engine_corpus().unwrap_or_else(|e| panic!("{e}"));

        assert_eq!(report.crates.len(), ENGINE_SHADER_REGISTRIES.len());
        for (crate_report, (crate_name, sets)) in report.crates.iter().zip(ENGINE_SHADER_REGISTRIES)
        {
            assert_eq!(crate_report.crate_name, *crate_name);
            assert_eq!(crate_report.set_count, sets.len());
            let expected_variants: usize = sets.iter().map(|s| s.define_sets.len()).sum();
            assert_eq!(
                crate_report.variant_count, expected_variants,
                "{crate_name}: one composed variant per registered define set"
            );
            assert_eq!(crate_report.variants.len(), crate_report.variant_count);
            assert!(
                crate_report.set_count > 0,
                "{crate_name}: a registered crate must declare at least one set"
            );
        }

        assert_eq!(
            report.total_sets,
            report.crates.iter().map(|c| c.set_count).sum::<usize>()
        );
        assert_eq!(
            report.total_variants,
            report.crates.iter().map(|c| c.variant_count).sum::<usize>()
        );
    }

    /// Variant identity within one set is unique: no two composed variants of
    /// the same set share a content key (defines are part of the key).
    #[test]
    fn content_keys_unique_within_each_set() {
        let report = validate_engine_corpus().unwrap_or_else(|e| panic!("{e}"));
        for crate_report in &report.crates {
            let mut keys: Vec<(&str, u64)> = crate_report
                .variants
                .iter()
                .map(|v| (v.set_name.as_str(), v.content_key))
                .collect();
            let before = keys.len();
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(
                keys.len(),
                before,
                "{}: duplicate (set, content_key) pair",
                crate_report.crate_name
            );
        }
    }

    const GOOD_WGSL: &str = "fn ok() -> f32 { return 1.0; }\n";
    const BROKEN_WGSL: &str = "fn bad( -> f32 {\n";

    /// A doctored bad variant surfaces with crate + set + defines context,
    /// and failures aggregate across sets instead of stopping at the first.
    #[test]
    fn doctored_bad_variants_aggregate_with_context() {
        const DOCTORED: &[ShaderVariantSet] = &[
            ShaderVariantSet {
                name: "good_set",
                root_path: "good.wgsl",
                root_source: GOOD_WGSL,
                includes: &[],
                define_sets: &[&[]],
            },
            ShaderVariantSet {
                name: "broken_syntax",
                root_path: "broken.wgsl",
                root_source: BROKEN_WGSL,
                includes: &[],
                define_sets: &[&["SOME_FLAG"]],
            },
            ShaderVariantSet {
                name: "broken_types",
                root_path: "types.wgsl",
                root_source: "@group(0) @binding(0) var<uniform> data: array<f32>;\n",
                includes: &[],
                define_sets: &[&[]],
            },
        ];

        let err = validate_registries(&[("doctored-crate", DOCTORED)])
            .expect_err("doctored registry must fail");

        assert_eq!(err.failures.len(), 2, "both broken sets must be reported");
        assert!(err
            .failures
            .iter()
            .all(|f| f.crate_name == "doctored-crate"));

        let syntax = &err.failures[0];
        assert_eq!(syntax.error.set_name, "broken_syntax");
        assert_eq!(
            syntax.error.defines,
            std::iter::once("SOME_FLAG".to_string()).collect::<BTreeSet<_>>()
        );
        assert!(
            syntax.error.message.contains("[broken.wgsl:1]"),
            "expected rewritten span in:\n{}",
            syntax.error.message
        );

        let rendered = err.to_string();
        assert!(rendered.contains("crate 'doctored-crate'"), "{rendered}");
        assert!(rendered.contains("broken_syntax"), "{rendered}");
        assert!(rendered.contains("broken_types"), "{rendered}");
    }

    /// A fully clean doctored registry reports exact counts and keys.
    #[test]
    fn report_counts_composed_variants_per_define_set() {
        const SMALL: &[ShaderVariantSet] = &[ShaderVariantSet {
            name: "flagged",
            root_path: "flagged.wgsl",
            root_source: "#ifdef FLAG\nfn a() -> f32 { return 1.0; }\n#else\nfn b() -> f32 { return 2.0; }\n#endif\n",
            includes: &[],
            define_sets: &[&[], &["FLAG"]],
        }];

        let report = validate_registries(&[("small", SMALL)]).unwrap();
        assert_eq!(report.total_sets, 1);
        assert_eq!(report.total_variants, 2);
        let variants = &report.crates[0].variants;
        assert_eq!(variants.len(), 2);
        assert_ne!(
            variants[0].content_key, variants[1].content_key,
            "defines participate in the content key"
        );
    }
}
