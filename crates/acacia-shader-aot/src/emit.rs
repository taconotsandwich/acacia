//! Per-target AOT emission over the validated engine shader corpus.
//!
//! [`emit_corpus`] compiles every composed variant of every registered
//! engine shader to backend artifacts: MSL source text (naga msl-out) and
//! SPIR-V words (naga spv-out). The fixed codegen options mirror what wgpu's
//! Metal and Vulkan HALs use at their defaults (robust bounds checks,
//! zero-initialized workgroup memory, original entry point naming where the
//! backend allows it); exact parity with wgpu internals is not a goal — the
//! consuming backends are user-owned.
//!
//! Each composed variant additionally carries naga-derived bind-layout
//! reflection ([`VariantReflection`]): per group, every binding with stage
//! visibility and its concrete WebGPU binding type, plus entry points and
//! compute workgroup sizes — the facts a hand-written backend needs to build
//! pipeline layouts without runtime reflection.
//!
//! [`write_artifact_tree`] stages the artifacts into a directory tree with
//! content-key-addressed filenames (reflection JSON under `reflect/`).
//! Nothing in the engine consumes these files yet: this is the staging
//! primitive a later pack step will build on.

pub(crate) mod backends;
mod reflect;

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use acacia_shader::validate_variant_set;

use crate::{CrateRegistry, ENGINE_SHADER_REGISTRIES};

use backends::{emit_msl, emit_spirv, parse_and_validate, resolve_overrides};

pub use reflect::{
    BindingArraySize, BindingType, ReflectedBinding, ReflectedEntryPoint, ReflectedGroup,
    StorageTextureAccess, TextureSampleType, TextureViewDimension, VariantReflection,
};

/// One emission backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmitTarget {
    /// Metal Shading Language source text.
    Msl,
    /// SPIR-V binary words, serialized little-endian.
    SpirV,
}

impl EmitTarget {
    /// Every supported backend, in stable order.
    pub const ALL: &'static [EmitTarget] = &[EmitTarget::Msl, EmitTarget::SpirV];

    /// Subdirectory name in the artifact tree.
    pub fn dir_name(self) -> &'static str {
        match self {
            Self::Msl => "msl",
            Self::SpirV => "spirv",
        }
    }

    /// Artifact filename extension.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Msl => "msl",
            Self::SpirV => "spv",
        }
    }
}

impl fmt::Display for EmitTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.dir_name())
    }
}

/// Pipeline stage of one entry point. The engine corpus only authors these
/// three; task/mesh stages are rejected during emission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryPointStage {
    Vertex,
    Fragment,
    Compute,
}

/// One entry point of an emitted artifact.
#[derive(Debug, Clone)]
pub struct EmittedEntryPoint {
    pub stage: EntryPointStage,
    /// Entry point name in the composed WGSL.
    pub name: String,
    /// Name in the emitted artifact. SPIR-V keeps WGSL names; MSL may rename
    /// to avoid reserved identifiers.
    pub emitted_name: String,
}

/// One per-variant, per-target compiled artifact.
#[derive(Debug, Clone)]
pub struct EmittedArtifact {
    pub crate_name: &'static str,
    pub set_name: String,
    pub defines: BTreeSet<String>,
    /// Same content key scheme as the runtime variant cache
    /// (see [`acacia_shader::content_key`]).
    pub content_key: u64,
    pub target: EmitTarget,
    /// MSL: UTF-8 source text. SPIR-V: words serialized little-endian.
    pub bytes: Vec<u8>,
    pub entry_points: Vec<EmittedEntryPoint>,
}

impl EmittedArtifact {
    /// Content-key-addressed filename inside the target's subdirectory.
    pub fn file_name(&self) -> String {
        format!(
            "{}.{:016x}.{}",
            self.set_name,
            self.content_key,
            self.target.extension()
        )
    }
}

/// Successful emission: every requested target compiled every composed
/// variant of the corpus.
#[derive(Debug, Clone)]
pub struct EmissionReport {
    pub artifacts: Vec<EmittedArtifact>,
    /// Baked bind-layout reflection, one record per composed variant
    /// (target-agnostic: both targets' artifacts share it).
    pub reflections: Vec<VariantReflection>,
    /// Composed variants each target was asked to compile.
    pub corpus_variants: usize,
}

impl EmissionReport {
    /// Artifacts emitted for one target.
    pub fn count_for(&self, target: EmitTarget) -> usize {
        self.artifacts.iter().filter(|a| a.target == target).count()
    }
}

impl fmt::Display for EmissionReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} artifacts from {} composed variants (msl: {}, spirv: {})",
            self.artifacts.len(),
            self.corpus_variants,
            self.count_for(EmitTarget::Msl),
            self.count_for(EmitTarget::SpirV)
        )
    }
}

/// One variant that failed to compile for one target. `target` is `None`
/// when the failure precedes codegen (composition or naga validation).
#[derive(Debug)]
pub struct EmissionFailure {
    pub crate_name: &'static str,
    pub set_name: String,
    pub defines: BTreeSet<String>,
    pub target: Option<EmitTarget>,
    pub message: String,
}

impl fmt::Display for EmissionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let defines: Vec<&str> = self.defines.iter().map(|s| s.as_str()).collect();
        let stage = self.target.map_or("wgsl", EmitTarget::dir_name);
        write!(
            f,
            "crate '{}' set '{}' [{}] ({}): {}",
            self.crate_name,
            self.set_name,
            defines.join(","),
            stage,
            self.message
        )
    }
}

/// Aggregated emission failure: EVERY failing (variant, target) pair, so one
/// run reports the full damage.
#[derive(Debug)]
pub struct EmissionError {
    pub failures: Vec<EmissionFailure>,
}

impl fmt::Display for EmissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "engine shader corpus emission failed ({} artifact(s)):",
            self.failures.len()
        )?;
        for failure in &self.failures {
            writeln!(f, "  {failure}")?;
        }
        Ok(())
    }
}

impl std::error::Error for EmissionError {}

/// Compile every composed variant of the engine corpus for each requested
/// target. All failures are aggregated; success means every (variant,
/// target) pair produced an artifact.
pub fn emit_corpus(targets: &[EmitTarget]) -> Result<EmissionReport, EmissionError> {
    emit_registries(ENGINE_SHADER_REGISTRIES, targets)
}

/// [`emit_corpus`] over an explicit registry list.
pub fn emit_registries(
    registries: &[CrateRegistry],
    targets: &[EmitTarget],
) -> Result<EmissionReport, EmissionError> {
    let mut artifacts = Vec::new();
    let mut reflections = Vec::new();
    let mut failures = Vec::new();
    let mut corpus_variants = 0;

    for (crate_name, sets) in registries {
        for set in *sets {
            let variants = match validate_variant_set(set) {
                Ok(variants) => variants,
                Err(error) => {
                    failures.push(EmissionFailure {
                        crate_name,
                        set_name: error.set_name,
                        defines: error.defines.clone(),
                        target: None,
                        message: error.message,
                    });
                    continue;
                }
            };

            for variant in variants {
                corpus_variants += 1;
                let (module, info) = match parse_and_validate(&variant.wgsl) {
                    Ok(pair) => pair,
                    Err(message) => {
                        failures.push(EmissionFailure {
                            crate_name,
                            set_name: variant.set_name.clone(),
                            defines: variant.defines.clone(),
                            target: None,
                            message,
                        });
                        continue;
                    }
                };
                let (module, info) = match resolve_overrides(&module, &info) {
                    Ok(pair) => pair,
                    Err(message) => {
                        failures.push(EmissionFailure {
                            crate_name,
                            set_name: variant.set_name.clone(),
                            defines: variant.defines.clone(),
                            target: None,
                            message,
                        });
                        continue;
                    }
                };

                // Reflection reads the same override-resolved module the
                // codegen backends consume; its facts are target-agnostic,
                // so a failure precedes (and skips) codegen.
                match reflect::reflect_module(&module, &info) {
                    Ok((groups, entry_points)) => reflections.push(VariantReflection {
                        crate_name: crate_name.to_string(),
                        set_name: variant.set_name.to_string(),
                        defines: variant.defines.clone(),
                        content_key: variant.content_key,
                        groups,
                        entry_points,
                    }),
                    Err(message) => {
                        failures.push(EmissionFailure {
                            crate_name,
                            set_name: variant.set_name.clone(),
                            defines: variant.defines.clone(),
                            target: None,
                            message,
                        });
                        continue;
                    }
                }

                for &target in targets {
                    let emitted = match target {
                        EmitTarget::Msl => emit_msl(&module, &info),
                        EmitTarget::SpirV => emit_spirv(&module, &info),
                    };
                    match emitted {
                        Ok((bytes, entry_points)) => artifacts.push(EmittedArtifact {
                            crate_name,
                            set_name: variant.set_name.clone(),
                            defines: variant.defines.clone(),
                            content_key: variant.content_key,
                            target,
                            bytes,
                            entry_points,
                        }),
                        Err(message) => failures.push(EmissionFailure {
                            crate_name,
                            set_name: variant.set_name.clone(),
                            defines: variant.defines.clone(),
                            target: Some(target),
                            message,
                        }),
                    }
                }
            }
        }
    }

    if failures.is_empty() {
        Ok(EmissionReport {
            artifacts,
            reflections,
            corpus_variants,
        })
    } else {
        Err(EmissionError { failures })
    }
}

/// Write every artifact under `root` as
/// `<root>/<target>/<set_name>.<content_key hex>.<ext>`, then every
/// per-variant reflection record as
/// `<root>/reflect/<set_name>.<content_key hex>.reflect.json`, returning the
/// written paths (artifacts in artifact order, then reflections in variant
/// order). Refuses to write the same path twice.
pub fn write_artifact_tree(report: &EmissionReport, root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut written = Vec::with_capacity(report.artifacts.len() + report.reflections.len());
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();

    for artifact in &report.artifacts {
        let dir = root.join(artifact.target.dir_name());
        fs::create_dir_all(&dir)?;
        let path = dir.join(artifact.file_name());
        if !seen.insert(path.clone()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("duplicate artifact path '{}'", path.display()),
            ));
        }
        fs::write(&path, &artifact.bytes)?;
        written.push(path);
    }

    for reflection in &report.reflections {
        let dir = root.join("reflect");
        fs::create_dir_all(&dir)?;
        let path = dir.join(reflection.file_name());
        if !seen.insert(path.clone()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("duplicate reflection path '{}'", path.display()),
            ));
        }
        let json = serde_json::to_vec_pretty(reflection)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        fs::write(&path, json)?;
        written.push(path);
    }

    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_shader::ShaderVariantSet;

    /// Exercises one of each resource class plus a written storage buffer.
    const RESOURCE_WGSL: &str = r#"struct Params { scale: f32 };
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(1) @binding(0) var<storage, read_write> out_data: array<vec4<f32>>;

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    return vec4<f32>(pos[idx] * params.scale, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let color = textureSample(tex, samp, pos.xy);
    out_data[0] = color;
    return color;
}
"#;

    const RESOURCE_SET: &[ShaderVariantSet] = &[ShaderVariantSet {
        name: "resource_set",
        root_path: "resource.wgsl",
        root_source: RESOURCE_WGSL,
        includes: &[],
        define_sets: &[&[]],
    }];

    #[test]
    fn emits_both_targets_with_real_bindings() {
        let report = emit_registries(&[("doctored-crate", RESOURCE_SET)], EmitTarget::ALL)
            .unwrap_or_else(|e| panic!("{e}"));

        assert_eq!(report.corpus_variants, 1);
        assert_eq!(report.count_for(EmitTarget::Msl), 1);
        assert_eq!(report.count_for(EmitTarget::SpirV), 1);

        let msl = report
            .artifacts
            .iter()
            .find(|a| a.target == EmitTarget::Msl)
            .unwrap();
        let source = std::str::from_utf8(&msl.bytes).expect("MSL must be UTF-8");
        assert!(source.contains("#include <metal_stdlib>"), "{source}");
        // Deterministic per-class slots: first buffer, texture, sampler all
        // land on slot 0; the read_write storage buffer is mutable (device).
        assert!(source.contains("[[buffer(0)]]"), "{source}");
        assert!(source.contains("[[texture(0)]]"), "{source}");
        assert!(source.contains("[[sampler(0)]]"), "{source}");
        assert_eq!(msl.entry_points.len(), 2);
        for ep in &msl.entry_points {
            assert!(
                source.contains(&ep.emitted_name),
                "MSL must contain entry point '{}'",
                ep.emitted_name
            );
        }

        let spirv = report
            .artifacts
            .iter()
            .find(|a| a.target == EmitTarget::SpirV)
            .unwrap();
        assert_eq!(spirv.bytes.len() % 4, 0);
        let magic = u32::from_le_bytes(spirv.bytes[0..4].try_into().unwrap());
        assert_eq!(magic, 0x0723_0203, "SPIR-V magic number");
        let version = u32::from_le_bytes(spirv.bytes[4..8].try_into().unwrap());
        assert_eq!(version, 0x0001_0300, "SPIR-V 1.3");
        assert_eq!(spirv.entry_points.len(), 2);
        assert_eq!(
            spirv.entry_points[0].name,
            spirv.entry_points[0].emitted_name
        );

        assert_eq!(msl.content_key, spirv.content_key);
        assert_eq!(
            msl.file_name(),
            format!("resource_set.{:016x}.msl", msl.content_key)
        );
    }

    #[test]
    fn reflection_captures_resource_shapes_and_visibility() {
        let report = emit_registries(&[("doctored-crate", RESOURCE_SET)], EmitTarget::ALL)
            .unwrap_or_else(|e| panic!("{e}"));

        assert_eq!(report.reflections.len(), 1);
        let reflection = &report.reflections[0];
        assert_eq!(reflection.crate_name, "doctored-crate");
        assert_eq!(reflection.set_name, "resource_set");
        assert_eq!(reflection.content_key, report.artifacts[0].content_key);
        assert_eq!(
            reflection.file_name(),
            format!("resource_set.{:016x}.reflect.json", reflection.content_key)
        );

        assert_eq!(reflection.groups.len(), 2);
        let group0 = &reflection.groups[0];
        assert_eq!(group0.group, 0);
        assert_eq!(group0.entries.len(), 3);

        let params = &group0.entries[0];
        assert_eq!(params.binding, 0);
        assert_eq!(params.visibility, vec![EntryPointStage::Vertex]);
        assert_eq!(params.count, None);
        assert_eq!(
            params.ty,
            BindingType::UniformBuffer {
                min_binding_size: Some(4),
            },
            "struct Params {{ scale: f32 }} is 4 bytes"
        );

        let tex = &group0.entries[1];
        assert_eq!(tex.binding, 1);
        assert_eq!(tex.visibility, vec![EntryPointStage::Fragment]);
        assert_eq!(
            tex.ty,
            BindingType::SampledTexture {
                sample_type: TextureSampleType::Float,
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            }
        );

        let samp = &group0.entries[2];
        assert_eq!(samp.binding, 2);
        assert_eq!(samp.visibility, vec![EntryPointStage::Fragment]);
        assert_eq!(samp.ty, BindingType::Sampler { comparison: false });

        let group1 = &reflection.groups[1];
        assert_eq!(group1.group, 1);
        assert_eq!(group1.entries.len(), 1);
        let out_data = &group1.entries[0];
        assert_eq!(out_data.binding, 0);
        assert_eq!(out_data.visibility, vec![EntryPointStage::Fragment]);
        assert_eq!(
            out_data.ty,
            BindingType::StorageBuffer {
                read_only: false,
                min_binding_size: Some(16),
            },
            "runtime-sized array is sized as one vec4<f32> element"
        );

        assert_eq!(reflection.entry_points.len(), 2);
        assert_eq!(reflection.entry_points[0].name, "vs_main");
        assert_eq!(reflection.entry_points[0].stage, EntryPointStage::Vertex);
        assert_eq!(reflection.entry_points[0].workgroup_size, None);
        assert_eq!(reflection.entry_points[1].name, "fs_main");
        assert_eq!(reflection.entry_points[1].stage, EntryPointStage::Fragment);
        assert_eq!(reflection.entry_points[1].workgroup_size, None);
    }

    #[test]
    fn broken_set_aggregates_pre_codegen_failure() {
        const BROKEN: &[ShaderVariantSet] = &[ShaderVariantSet {
            name: "broken",
            root_path: "broken.wgsl",
            root_source: "fn bad( -> f32 {\n",
            includes: &[],
            define_sets: &[&[]],
        }];

        let err = emit_registries(&[("doctored-crate", BROKEN)], EmitTarget::ALL)
            .expect_err("broken WGSL must fail emission");
        assert_eq!(err.failures.len(), 1);
        let failure = &err.failures[0];
        assert_eq!(failure.crate_name, "doctored-crate");
        assert_eq!(failure.set_name, "broken");
        assert_eq!(failure.target, None, "failure precedes codegen");
        assert!(err.to_string().contains("(wgsl)"), "{err}");
    }
}
