#[cfg(feature = "shader-compiler")]
mod compiler;

#[cfg(any(test, feature = "shader-compiler"))]
use std::collections::HashMap;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[cfg(any(test, feature = "shader-compiler"))]
use acacia_asset::ImportTarget;
use acacia_asset::{
    AssetRegistry, CompiledOutput, CompiledOutputState, ImportManifest, ImportRole, ManifestOutput, ProjectImportWrite,
    Sha256Digest,
};
use acacia_core::AssetId;
#[cfg(any(test, feature = "shader-compiler"))]
use acacia_core::ShaderBackend;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};
#[cfg(any(test, feature = "shader-compiler"))]
use acacia_project::manifest::ProjectKind;
use acacia_project::manifest::{ManifestError, ProjectManifest};

use super::failure::project_failure;
use super::paths::source_path_from_registry_path;
use super::publication::{artifact_change, artifact_contents_equal};
use super::{ArtifactChange, ArtifactChangeKind, ImportBatchCancellation, ImportOutcome, ImportPipeline};

#[cfg(feature = "shader-compiler")]
pub use compiler::{ProjectMaterialInputs, collect_project_material_inputs};

pub(crate) const SHADER_TYPE_NAME: &str = "acacia.shader.shader";
pub(crate) const MATERIAL_SHADER_TYPE_NAME: &str = "acacia.material.materialshader";
pub(crate) const MATERIAL_INSTANCE_TYPE_NAME: &str = "acacia.material.materialinstance";

/// A newly emitted or updated Stage 2 compile failure for a project shader or
/// material asset.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CompiledAssetDiagnostic {
    pub asset_id: AssetId,
    pub source_path: String,
    pub message: String,
    pub input_sha256: Sha256Digest,
}

/// Summary of Stage 2 project shader and material compilation for one commit.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMaterialCompileReport {
    /// True when Stage 2 ran the compiler; false when skipped via matching
    /// stamp or when the target has no project shader or material inputs.
    pub compiled: bool,
    pub shader_backend_compiles: usize,
    pub shader_backend_cache_hits: usize,
    pub material_shader_compiles: usize,
    pub material_shader_cache_hits: usize,
    pub material_instance_compiles: usize,
    pub material_instance_cache_hits: usize,
    pub skipped_unchanged_failures: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Stage2PublishResult {
    pub(crate) report: ProjectMaterialCompileReport,
    pub(crate) compiled_diagnostics: Vec<CompiledAssetDiagnostic>,
    pub(crate) handled_ids: HashSet<AssetId>,
    pub(crate) asset_changes: BTreeMap<uuid::Uuid, Stage2AssetChange>,
}

#[derive(Clone, Debug)]
pub(crate) struct Stage2AssetChange {
    pub(crate) asset_id: AssetId,
    pub(crate) change: ArtifactChange,
    pub(crate) source_path: String,
    pub(crate) importer_id: String,
}

#[derive(Clone, Debug)]
pub(super) struct CollectedMaterialEntry {
    pub(super) asset_id: AssetId,
    #[cfg(feature = "shader-compiler")]
    pub(super) virtual_path: String,
    pub(super) type_name: String,
    pub(super) raw_sha256: Sha256Digest,
}

#[cfg(feature = "shader-compiler")]
#[derive(Clone, Debug)]
pub(super) struct ProjectStage2Settings {
    pub(super) has_rendering: bool,
    pub(super) has_surface_passes: bool,
    pub(super) allow_compute: bool,
    pub(super) project_kind: ProjectKind,
}

pub(crate) fn is_project_material_type(type_name: &str) -> bool {
    matches!(
        type_name,
        SHADER_TYPE_NAME | MATERIAL_SHADER_TYPE_NAME | MATERIAL_INSTANCE_TYPE_NAME
    )
}

/// Resolve the graphics shader backends compiled for `target` under
/// `project_kind` and whether the project enables `acacia-rendering`.
#[cfg(any(test, feature = "shader-compiler"))]
pub(crate) fn resolve_target_backends(
    target: &ImportTarget,
    project_kind: ProjectKind,
    has_rendering: bool,
) -> Vec<ShaderBackend> {
    if !has_rendering || target.role() == ImportRole::Server {
        return Vec::new();
    }
    let native = native_backend_for_platform(target.platform());
    match target.role() {
        ImportRole::Editor => match native {
            ShaderBackend::Wgpu => vec![ShaderBackend::Wgpu],
            backend => vec![backend, ShaderBackend::Wgpu],
        },
        ImportRole::Client => match (project_kind, native) {
            (ProjectKind::Runtime, backend) => vec![backend],
            (ProjectKind::Tool, ShaderBackend::Wgpu) => vec![ShaderBackend::Wgpu],
            (ProjectKind::Tool, backend) => vec![backend, ShaderBackend::Wgpu],
        },
        ImportRole::Server => Vec::new(),
    }
}

#[cfg(any(test, feature = "shader-compiler"))]
fn native_backend_for_platform(platform: &str) -> ShaderBackend {
    match platform {
        "macos" => ShaderBackend::Metal,
        "windows" | "linux" | "steamos" | "fedora" | "ubuntu" => ShaderBackend::Ash,
        _ => ShaderBackend::Wgpu,
    }
}

/// Return the root Stage 2 compile failures currently recorded in `manifest`,
/// omitting downstream failures caused by an already-failing shader or
/// material dependency.
pub fn root_compiled_asset_diagnostics(manifest: &ImportManifest) -> Vec<CompiledAssetDiagnostic> {
    let mut failed_ids = HashSet::new();
    let mut failed_shaders: Vec<(AssetId, &str)> = Vec::new();
    for compiled in manifest.compiled_outputs() {
        if let CompiledOutputState::Failed { source_path, .. } = &compiled.state {
            failed_ids.insert(compiled.asset_id);
            if compiled.type_name == SHADER_TYPE_NAME {
                failed_shaders.push((compiled.asset_id, source_path.as_str()));
            }
        }
    }
    if failed_ids.is_empty() {
        return Vec::new();
    }

    let mut diagnostics = Vec::new();
    for compiled in manifest.compiled_outputs() {
        let CompiledOutputState::Failed {
            source_path,
            message,
            input_sha256,
            ..
        } = &compiled.state
        else {
            continue;
        };
        if is_dependent_failure(manifest, compiled, source_path, message, &failed_ids, &failed_shaders) {
            continue;
        }
        diagnostics.push(CompiledAssetDiagnostic {
            asset_id: compiled.asset_id,
            source_path: source_path.clone(),
            message: message.clone(),
            input_sha256: input_sha256.clone(),
        });
    }
    diagnostics.sort_by(|left, right| {
        left.source_path
            .cmp(&right.source_path)
            .then_with(|| left.asset_id.value().cmp(&right.asset_id.value()))
    });
    diagnostics
}

fn is_dependent_failure(
    manifest: &ImportManifest,
    compiled: &CompiledOutput,
    source_path: &str,
    message: &str,
    failed_ids: &HashSet<AssetId>,
    failed_shaders: &[(AssetId, &str)],
) -> bool {
    if compiled.type_name == SHADER_TYPE_NAME {
        let own_marker = format!("[{source_path}:");
        if message.contains(&own_marker) {
            return false;
        }
        return failed_shaders.iter().any(|(other_id, other_path)| {
            *other_id != compiled.asset_id && message.contains(&format!("[{other_path}:"))
        });
    }
    manifest
        .output(compiled.asset_id)
        .is_some_and(|raw| raw.dependencies.iter().any(|dep| failed_ids.contains(dep)))
}

#[cfg(any(test, feature = "shader-compiler"))]
pub(super) fn diff_root_compiled_diagnostics(
    previous: Option<&ImportManifest>,
    current: &ImportManifest,
) -> Vec<CompiledAssetDiagnostic> {
    let previous_roots: HashMap<AssetId, CompiledAssetDiagnostic> = previous
        .map(root_compiled_asset_diagnostics)
        .unwrap_or_default()
        .into_iter()
        .map(|diag| (diag.asset_id, diag))
        .collect();

    root_compiled_asset_diagnostics(current)
        .into_iter()
        .filter(|current_diag| match previous_roots.get(&current_diag.asset_id) {
            Some(prev) => prev.message != current_diag.message || prev.source_path != current_diag.source_path,
            None => true,
        })
        .collect()
}

pub(super) fn collect_manifest_material_entries(
    registry: &AssetRegistry,
    manifest: &ImportManifest,
    include_editor_only: bool,
) -> Vec<CollectedMaterialEntry> {
    let mut entries = Vec::new();
    for entry in registry.all_entries() {
        if !include_editor_only && entry.key().is_editor_only() {
            continue;
        }
        if !is_project_material_type(entry.type_name()) {
            continue;
        }
        let Some(raw) = manifest.output(entry.id()) else {
            continue;
        };
        if !is_project_material_type(&raw.type_name) {
            continue;
        }
        entries.push(CollectedMaterialEntry {
            asset_id: entry.id(),
            #[cfg(feature = "shader-compiler")]
            virtual_path: entry.key().path_without_scheme().to_owned(),
            type_name: raw.type_name.clone(),
            raw_sha256: raw.object_sha256.clone(),
        });
    }
    entries.sort_by_key(|entry| entry.asset_id.value());
    entries
}

#[cfg(not(feature = "shader-compiler"))]
fn compiled_state_matches_build_only(manifest: &ImportManifest, entries: &[CollectedMaterialEntry]) -> bool {
    if manifest.shader_library().is_some() {
        return false;
    }
    let expected: BTreeMap<uuid::Uuid, (&str, &Sha256Digest)> = entries
        .iter()
        .map(|entry| (entry.asset_id.value(), (entry.type_name.as_str(), &entry.raw_sha256)))
        .collect();
    let mut seen = 0usize;
    for compiled in manifest.compiled_outputs() {
        let Some(&(expected_type, expected_sha)) = expected.get(&compiled.asset_id.value()) else {
            return false;
        };
        if compiled.type_name != expected_type {
            return false;
        }
        match &compiled.state {
            CompiledOutputState::BuildOnly { input_sha256 } if input_sha256 == expected_sha => {}
            _ => return false,
        }
        seen += 1;
    }
    seen == expected.len()
}

#[cfg(not(feature = "shader-compiler"))]
fn has_rendering_package(project_root: &Path, fallback_packages: &[String]) -> Result<bool, String> {
    match ProjectManifest::load(project_root) {
        Ok(manifest) => {
            let resolved = manifest.resolve_engine_packages().map_err(|error| error.to_string())?;
            Ok(resolved.contains("acacia-rendering"))
        }
        Err(ManifestError::NotFound { .. }) => {
            Ok(fallback_packages.iter().any(|package| package == "acacia-rendering"))
        }
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(feature = "shader-compiler")]
pub(super) fn resolve_project_settings(
    project_root: &Path,
    fallback_packages: &[String],
) -> Result<ProjectStage2Settings, String> {
    match ProjectManifest::load(project_root) {
        Ok(manifest) => {
            let resolved = manifest.resolve_engine_packages().map_err(|error| error.to_string())?;
            Ok(ProjectStage2Settings {
                has_rendering: resolved.contains("acacia-rendering"),
                has_surface_passes: resolved.contains("acacia-rendering3d"),
                allow_compute: resolved.contains("acacia-compute"),
                project_kind: manifest.project.kind,
            })
        }
        Err(ManifestError::NotFound { .. }) => Ok(ProjectStage2Settings {
            has_rendering: fallback_packages.iter().any(|package| package == "acacia-rendering"),
            has_surface_passes: fallback_packages.iter().any(|package| package == "acacia-rendering3d"),
            allow_compute: fallback_packages.iter().any(|package| package == "acacia-compute"),
            project_kind: ProjectKind::Runtime,
        }),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) fn compute_stage2_asset_changes(
    previous: Option<&ImportManifest>,
    current: &ImportManifest,
    registry: &AssetRegistry,
    write: &ProjectImportWrite,
) -> (HashSet<AssetId>, BTreeMap<uuid::Uuid, Stage2AssetChange>) {
    let mut handled_ids = HashSet::new();
    if let Some(prev) = previous {
        for compiled in prev.compiled_outputs() {
            handled_ids.insert(compiled.asset_id);
        }
    }
    for compiled in current.compiled_outputs() {
        handled_ids.insert(compiled.asset_id);
    }

    let mut asset_changes = BTreeMap::new();
    for &asset_id in &handled_ids {
        let prev_pub = previous.and_then(|manifest| manifest.published_output(asset_id));
        let curr_pub = current.published_output(asset_id);
        let prev_state = previous
            .and_then(|manifest| manifest.compiled_output(asset_id))
            .map(|compiled| &compiled.state);
        let curr_state = current.compiled_output(asset_id).map(|compiled| &compiled.state);

        let change = match (prev_pub, curr_pub) {
            (None, Some(curr)) => Some(artifact_change(ArtifactChangeKind::Added, &curr, write)),
            (Some(prev), None) => Some(artifact_change(ArtifactChangeKind::Removed, &prev, write)),
            (Some(prev), Some(curr)) => {
                let kind = if published_artifact_changed(&prev, &curr, prev_state, curr_state) {
                    ArtifactChangeKind::Updated
                } else {
                    ArtifactChangeKind::Unchanged
                };
                Some(artifact_change(kind, &curr, write))
            }
            (None, None) => None,
        };

        if let Some(change) = change {
            let (source_path, importer_id) = asset_outcome_metadata(asset_id, current, previous, registry);
            asset_changes.insert(
                asset_id.value(),
                Stage2AssetChange {
                    asset_id,
                    change,
                    source_path,
                    importer_id,
                },
            );
        }
    }

    (handled_ids, asset_changes)
}

fn published_artifact_changed(
    prev: &ManifestOutput,
    curr: &ManifestOutput,
    prev_state: Option<&CompiledOutputState>,
    curr_state: Option<&CompiledOutputState>,
) -> bool {
    if !artifact_contents_equal(prev, curr) {
        return true;
    }
    if curr.type_name == SHADER_TYPE_NAME
        && let Some(CompiledOutputState::Ready {
            input_sha256: curr_input,
            ..
        }) = curr_state
    {
        return !matches!(
            prev_state,
            Some(CompiledOutputState::Ready {
                input_sha256: prev_input,
                ..
            }) if prev_input == curr_input
        );
    }
    false
}

fn asset_outcome_metadata(
    asset_id: AssetId,
    current: &ImportManifest,
    previous: Option<&ImportManifest>,
    registry: &AssetRegistry,
) -> (String, String) {
    if let Some(record) = current
        .record_for_output(asset_id)
        .or_else(|| previous.and_then(|manifest| manifest.record_for_output(asset_id)))
    {
        let key_path = record.action.primary().source_key().path_without_scheme();
        let source_path = source_path_from_registry_path(key_path).unwrap_or(key_path).to_owned();
        let importer_id = record.action.importer().importer_id().to_owned();
        return (source_path, importer_id);
    }
    if let Some(entry) = registry.lookup(asset_id) {
        let source_path = source_path_from_registry_path(entry.path())
            .unwrap_or(entry.path())
            .to_owned();
        let importer_id = entry
            .importer()
            .map(|binding| binding.importer_id().to_owned())
            .unwrap_or_else(|| "project-materials".to_owned());
        return (source_path, importer_id);
    }
    (asset_id.to_string(), "project-materials".to_owned())
}

pub(crate) fn merge_stage2_outcomes(outcomes: &mut Vec<ImportOutcome>, stage2: &Stage2PublishResult) {
    if stage2.handled_ids.is_empty() {
        return;
    }
    let mut covered = HashSet::new();
    for outcome in outcomes.iter_mut() {
        outcome
            .artifacts
            .retain(|artifact| !stage2.handled_ids.contains(&artifact.asset_id));
        if stage2.handled_ids.contains(&outcome.asset_id) {
            covered.insert(outcome.asset_id);
            if let Some(asset_change) = stage2.asset_changes.get(&outcome.asset_id.value()) {
                outcome.artifacts.push(asset_change.change.clone());
                sort_artifacts(&mut outcome.artifacts);
            }
        }
    }

    for asset_change in stage2.asset_changes.values() {
        if covered.contains(&asset_change.asset_id) || asset_change.change.kind == ArtifactChangeKind::Unchanged {
            continue;
        }
        outcomes.push(ImportOutcome {
            asset_id: asset_change.asset_id,
            importer_id: asset_change.importer_id.clone(),
            source_path: asset_change.source_path.clone(),
            executed: false,
            artifacts: vec![asset_change.change.clone()],
        });
    }
}

pub(crate) fn merge_stage2_single_outcome(outcome: &mut ImportOutcome, stage2: &Stage2PublishResult) {
    if stage2.handled_ids.is_empty() {
        return;
    }
    outcome
        .artifacts
        .retain(|artifact| !stage2.handled_ids.contains(&artifact.asset_id));
    if let Some(asset_change) = stage2.asset_changes.get(&outcome.asset_id.value()) {
        outcome.artifacts.push(asset_change.change.clone());
        sort_artifacts(&mut outcome.artifacts);
    }
}

fn sort_artifacts(artifacts: &mut [ArtifactChange]) {
    artifacts.sort_by(|left, right| {
        left.asset_id
            .to_string()
            .cmp(&right.asset_id.to_string())
            .then_with(|| left.kind.cmp(&right.kind))
    });
}

impl ImportPipeline {
    pub(crate) fn has_pending_stage2_changes(&self) -> Result<bool, ImportFailure> {
        let include_editor_only = self.target.role() == ImportRole::Editor;
        #[cfg(feature = "shader-compiler")]
        {
            let entries = collect_manifest_material_entries(&self.registry, &self.manifest, include_editor_only);
            if entries.is_empty() {
                return Ok(
                    self.manifest.shader_library().is_some() || self.manifest.compiled_outputs().next().is_some()
                );
            }
            compiler::has_pending_stage2_changes(self, &entries, include_editor_only)
        }
        #[cfg(not(feature = "shader-compiler"))]
        {
            let entries = collect_manifest_material_entries(&self.registry, &self.manifest, include_editor_only);
            if entries.is_empty() {
                return Ok(
                    self.manifest.shader_library().is_some() || self.manifest.compiled_outputs().next().is_some()
                );
            }
            let has_rendering = has_rendering_package(&self.project_root, self.importer_registry.engine_packages())
                .map_err(|error| {
                    project_failure(
                        &self.project_root,
                        &self.target,
                        ImportFailurePhase::Preparation,
                        ImportFailureKind::InvalidInput,
                        error,
                    )
                })?;
            if !has_rendering {
                return Ok(!compiled_state_matches_build_only(&self.manifest, &entries));
            }
            Err(project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::ImporterUnavailable,
                "project contains shader or material assets but acacia-import was built \
                 without the 'shader-compiler' feature",
            ))
        }
    }

    pub(crate) fn run_stage2(
        &mut self,
        write: &ProjectImportWrite,
        previous_manifest: Option<&ImportManifest>,
        cancellation: Option<&ImportBatchCancellation>,
    ) -> Result<Stage2PublishResult, ImportFailure> {
        let include_editor_only = self.target.role() == ImportRole::Editor;
        #[cfg(feature = "shader-compiler")]
        {
            let entries = collect_manifest_material_entries(&self.registry, &self.manifest, include_editor_only);
            if entries.is_empty() {
                return self.clear_stage2_outputs(write, previous_manifest);
            }
            compiler::run_stage2(
                self,
                write,
                previous_manifest,
                &entries,
                include_editor_only,
                cancellation,
            )
        }
        #[cfg(not(feature = "shader-compiler"))]
        {
            let _ = cancellation;
            let entries = collect_manifest_material_entries(&self.registry, &self.manifest, include_editor_only);
            if entries.is_empty() {
                return self.clear_stage2_outputs(write, previous_manifest);
            }
            let has_rendering = has_rendering_package(&self.project_root, self.importer_registry.engine_packages())
                .map_err(|error| {
                    project_failure(
                        &self.project_root,
                        &self.target,
                        ImportFailurePhase::Publication,
                        ImportFailureKind::InvalidInput,
                        error,
                    )
                })?;
            if !has_rendering {
                return self.record_build_only_stage2_outputs(write, previous_manifest, &entries);
            }
            Err(project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Publication,
                ImportFailureKind::ImporterUnavailable,
                "project contains shader or material assets but acacia-import was built \
                 without the 'shader-compiler' feature",
            ))
        }
    }

    #[cfg(not(feature = "shader-compiler"))]
    fn record_build_only_stage2_outputs(
        &mut self,
        write: &ProjectImportWrite,
        previous_manifest: Option<&ImportManifest>,
        entries: &[CollectedMaterialEntry],
    ) -> Result<Stage2PublishResult, ImportFailure> {
        let compiled_outputs = entries
            .iter()
            .map(|entry| CompiledOutput {
                asset_id: entry.asset_id,
                type_name: entry.type_name.clone(),
                state: CompiledOutputState::BuildOnly {
                    input_sha256: entry.raw_sha256.clone(),
                },
            })
            .collect();
        self.manifest
            .set_compiled_outputs(compiled_outputs, None)
            .map_err(|error| {
                project_failure(
                    &self.project_root,
                    &self.target,
                    ImportFailurePhase::Publication,
                    ImportFailureKind::StoreRejected,
                    error,
                )
            })?;
        let (handled_ids, asset_changes) =
            compute_stage2_asset_changes(previous_manifest, &self.manifest, &self.registry, write);
        Ok(Stage2PublishResult {
            report: ProjectMaterialCompileReport::default(),
            compiled_diagnostics: Vec::new(),
            handled_ids,
            asset_changes,
        })
    }

    fn clear_stage2_outputs(
        &mut self,
        write: &ProjectImportWrite,
        previous_manifest: Option<&ImportManifest>,
    ) -> Result<Stage2PublishResult, ImportFailure> {
        self.manifest.set_compiled_outputs(Vec::new(), None).map_err(|error| {
            project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        let (handled_ids, asset_changes) =
            compute_stage2_asset_changes(previous_manifest, &self.manifest, &self.registry, write);
        Ok(Stage2PublishResult {
            report: ProjectMaterialCompileReport::default(),
            compiled_diagnostics: Vec::new(),
            handled_ids,
            asset_changes,
        })
    }
}

#[cfg(test)]
#[path = "../../tests/pipeline/project_materials_unit.rs"]
mod tests;
