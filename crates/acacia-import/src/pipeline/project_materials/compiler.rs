use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, CompiledArtifactRef, CompiledOutput, CompiledOutputState, CompiledShaderLibrary,
    ImportManifest, ImportRole, ImportTarget, ProjectImportStore, ProjectImportWrite, Sha256Digest, hash_bytes,
    hash_file,
};
use acacia_core::{AssetId, ShaderBackend};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};
use acacia_process_supervisor::ProcessRunErrorKind;
use acacia_rendering_shader_aot::{
    CompiledAssetOutput, PreviousCompiledMaterial, PreviousCompiledShader, PreviousFailedInput,
    PreviousProjectMaterialState, ProjectMaterialCompileRequest, ProjectMaterialInput, ProjectShaderInput,
    SurfaceShaderContracts, compile_project_materials, project_material_compiler_stamp,
};
use acacia_shader::{ShaderLibrary, VariantKey};
use acacia_shader_aot::ShaderLibraryBuildError;

use super::super::failure::project_failure;
use super::super::{ImportBatchCancellation, ImportPipeline};
use super::{
    CollectedMaterialEntry, MATERIAL_INSTANCE_TYPE_NAME, MATERIAL_SHADER_TYPE_NAME, ProjectMaterialCompileReport,
    SHADER_TYPE_NAME, Stage2PublishResult, collect_manifest_material_entries, compute_stage2_asset_changes,
    diff_root_compiled_diagnostics, resolve_project_settings, resolve_target_backends,
};

/// Collected Stage 1 project shader and material inputs together with their
/// deterministic compilation stamp and manifest freshness check.
#[derive(Debug, Clone)]
pub struct ProjectMaterialInputs {
    pub shaders: Vec<ProjectShaderInput>,
    pub material_shaders: Vec<ProjectMaterialInput>,
    pub material_instances: Vec<ProjectMaterialInput>,
    pub backends: Vec<ShaderBackend>,
    pub allow_compute: bool,
    pub include_editor_only: bool,
    pub compilation_stamp: Sha256Digest,
    /// True when the store's manifest for the requested target already holds
    /// valid compiled outputs and shader library matching `compilation_stamp`.
    pub manifest_up_to_date: bool,
}

impl ProjectMaterialInputs {
    pub fn is_empty(&self) -> bool {
        self.shaders.is_empty() && self.material_shaders.is_empty() && self.material_instances.is_empty()
    }
}

/// Collect raw project `.wgsl`, `MaterialShader`, and `MaterialInstance`
/// inputs from `store` for `target`, compute their deterministic Stage 2
/// compilation stamp, and check whether the target manifest's compiled outputs
/// already match that stamp with valid objects on disk.
///
/// `has_surface_passes` says whether the project has the engine package whose
/// passes draw authored surface materials.
pub fn collect_project_material_inputs(
    store: &ProjectImportStore,
    target: &ImportTarget,
    backends: &[ShaderBackend],
    allow_compute: bool,
    has_surface_passes: bool,
) -> Result<ProjectMaterialInputs, AssetRegistryError> {
    let include_editor_only = target.role() == ImportRole::Editor;
    let manifest = store.manifest(target);
    let entries = manifest
        .map(|manifest| collect_manifest_material_entries(store.registry(), manifest, include_editor_only))
        .unwrap_or_default();

    let surface_contracts = surface_shader_contracts(has_surface_passes);
    let stamp_bytes = compute_stamp_for_entries(
        backends,
        allow_compute,
        include_editor_only,
        surface_contracts.as_ref(),
        &entries,
    )
    .map_err(AssetRegistryError::Import)?;
    let compilation_stamp = Sha256Digest::from_bytes(stamp_bytes);

    let manifest_up_to_date = if entries.is_empty() {
        manifest
            .is_none_or(|manifest| manifest.shader_library().is_none() && manifest.compiled_outputs().next().is_none())
    } else {
        manifest.is_some_and(|manifest| {
            compiled_state_matches_stamp(manifest, &entries, backends, &compilation_stamp, |digest| {
                object_is_valid(&store.object_path(digest), digest)
            })
        })
    };

    let loaded = read_material_inputs(&entries, |entry| {
        store.read_raw_output(target, entry.asset_id)?.ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "raw Stage 1 output for '{}' ({}) is missing from import store",
                entry.virtual_path, entry.asset_id
            ))
        })
    })?;

    Ok(ProjectMaterialInputs {
        shaders: loaded.shaders,
        material_shaders: loaded.material_shaders,
        material_instances: loaded.material_instances,
        backends: backends.to_vec(),
        allow_compute,
        include_editor_only,
        compilation_stamp,
        manifest_up_to_date,
    })
}

pub(super) fn has_pending_stage2_changes(
    pipeline: &ImportPipeline,
    entries: &[CollectedMaterialEntry],
    include_editor_only: bool,
) -> Result<bool, ImportFailure> {
    let settings = resolve_project_settings(&pipeline.project_root, pipeline.importer_registry.engine_packages())
        .map_err(|error| {
            project_failure(
                &pipeline.project_root,
                &pipeline.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                error,
            )
        })?;
    let backends = resolve_target_backends(&pipeline.target, settings.project_kind, settings.has_rendering);
    let surface_contracts = surface_shader_contracts(settings.has_surface_passes);
    let stamp_bytes = compute_stamp_for_entries(
        &backends,
        settings.allow_compute,
        include_editor_only,
        surface_contracts.as_ref(),
        entries,
    )
    .map_err(|error| {
        project_failure(
            &pipeline.project_root,
            &pipeline.target,
            ImportFailurePhase::Preparation,
            ImportFailureKind::ImporterRejected,
            error,
        )
    })?;
    let compilation_stamp = Sha256Digest::from_bytes(stamp_bytes);

    let up_to_date =
        compiled_state_matches_stamp(&pipeline.manifest, entries, &backends, &compilation_stamp, |digest| {
            pipeline_object_is_valid(pipeline, digest)
        });
    Ok(!up_to_date)
}

pub(super) fn run_stage2(
    pipeline: &mut ImportPipeline,
    write: &ProjectImportWrite,
    previous_manifest: Option<&ImportManifest>,
    entries: &[CollectedMaterialEntry],
    include_editor_only: bool,
    cancellation: Option<&ImportBatchCancellation>,
) -> Result<Stage2PublishResult, ImportFailure> {
    let settings = resolve_project_settings(&pipeline.project_root, pipeline.importer_registry.engine_packages())
        .map_err(|error| {
            project_failure(
                &pipeline.project_root,
                &pipeline.target,
                ImportFailurePhase::Publication,
                ImportFailureKind::InvalidInput,
                error,
            )
        })?;
    let backends = resolve_target_backends(&pipeline.target, settings.project_kind, settings.has_rendering);
    let surface_contracts = surface_shader_contracts(settings.has_surface_passes);
    let stamp_bytes = compute_stamp_for_entries(
        &backends,
        settings.allow_compute,
        include_editor_only,
        surface_contracts.as_ref(),
        entries,
    )
    .map_err(|error| {
        project_failure(
            &pipeline.project_root,
            &pipeline.target,
            ImportFailurePhase::Publication,
            ImportFailureKind::ImporterRejected,
            error,
        )
    })?;
    let compilation_stamp = Sha256Digest::from_bytes(stamp_bytes);

    if let Some(previous) = previous_manifest
        && compiled_state_matches_stamp(previous, entries, &backends, &compilation_stamp, |digest| {
            unchanged_object_is_valid(pipeline, &write.object_path(digest), digest)
        })
    {
        let carried_outputs = previous.compiled_outputs().cloned().collect();
        let carried_library = previous.shader_library().cloned();
        pipeline
            .manifest
            .set_compiled_outputs(carried_outputs, carried_library)
            .map_err(|error| {
                project_failure(
                    &pipeline.project_root,
                    &pipeline.target,
                    ImportFailurePhase::Publication,
                    ImportFailureKind::StoreRejected,
                    error,
                )
            })?;
        let compiled_diagnostics = diff_root_compiled_diagnostics(previous_manifest, &pipeline.manifest);
        let (handled_ids, asset_changes) =
            compute_stage2_asset_changes(previous_manifest, &pipeline.manifest, &pipeline.registry, write);
        return Ok(Stage2PublishResult {
            report: ProjectMaterialCompileReport::default(),
            compiled_diagnostics,
            handled_ids,
            asset_changes,
        });
    }

    let loaded = read_material_inputs(entries, |entry| {
        read_verified_object(&write.object_path(&entry.raw_sha256), &entry.raw_sha256)
    })
    .map_err(|error| {
        project_failure(
            &pipeline.project_root,
            &pipeline.target,
            ImportFailurePhase::Publication,
            ImportFailureKind::StoreRejected,
            error,
        )
    })?;

    let previous_state = build_previous_state(previous_manifest, write);
    let cache_dir = acacia_paths::project_shaders_dir(&pipeline.project_root);
    let isolate_failures = pipeline.target.role() == ImportRole::Editor;
    let should_cancel = || cancellation.is_some_and(ImportBatchCancellation::is_cancelled);

    let compile_output = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: &cache_dir,
        backends: &backends,
        allow_compute: settings.allow_compute,
        include_editor_only,
        isolate_failures,
        surface_contracts,
        shaders: &loaded.shaders,
        material_shaders: &loaded.material_shaders,
        material_instances: &loaded.material_instances,
        previous: &previous_state,
        deadline: None,
        should_cancel: &should_cancel,
    })
    .map_err(|error| match error {
        ShaderLibraryBuildError::Process(process) => {
            let kind = match process.kind {
                ProcessRunErrorKind::Canceled => ImportFailureKind::Canceled,
                ProcessRunErrorKind::Deadline => ImportFailureKind::TimedOut,
                _ => ImportFailureKind::ImporterRejected,
            };
            project_failure(
                &pipeline.project_root,
                &pipeline.target,
                ImportFailurePhase::Publication,
                kind,
                &process,
            )
            .with_process(process)
        }
        ShaderLibraryBuildError::Build(message) => project_failure(
            &pipeline.project_root,
            &pipeline.target,
            ImportFailurePhase::Publication,
            ImportFailureKind::ImporterRejected,
            message,
        ),
    })?;

    let library_bytes = compile_output.shader_library.encode().map_err(|error| {
        project_failure(
            &pipeline.project_root,
            &pipeline.target,
            ImportFailurePhase::Publication,
            ImportFailureKind::StoreRejected,
            error,
        )
    })?;

    let (compiled_outputs, library_sha256) = stage_compiled_outputs(
        write,
        previous_manifest,
        entries,
        &compile_output.outputs,
        &library_bytes,
    )
    .map_err(|error| {
        project_failure(
            &pipeline.project_root,
            &pipeline.target,
            ImportFailurePhase::Publication,
            ImportFailureKind::StoreRejected,
            error,
        )
    })?;

    let compiled_library = CompiledShaderLibrary {
        object_sha256: library_sha256,
        backends: sorted_backend_names(&backends),
        compilation_stamp: Sha256Digest::from_bytes(compile_output.compilation_stamp),
    };
    pipeline
        .manifest
        .set_compiled_outputs(compiled_outputs, Some(compiled_library))
        .map_err(|error| {
            project_failure(
                &pipeline.project_root,
                &pipeline.target,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;

    let compiled_diagnostics = diff_root_compiled_diagnostics(previous_manifest, &pipeline.manifest);
    let (handled_ids, asset_changes) =
        compute_stage2_asset_changes(previous_manifest, &pipeline.manifest, &pipeline.registry, write);

    let stats = compile_output.stats;
    Ok(Stage2PublishResult {
        report: ProjectMaterialCompileReport {
            compiled: true,
            shader_backend_compiles: stats.shader_backend_compiles,
            shader_backend_cache_hits: stats.shader_backend_cache_hits,
            material_shader_compiles: stats.material_shader_compiles,
            material_shader_cache_hits: stats.material_shader_cache_hits,
            material_instance_compiles: stats.material_instance_compiles,
            material_instance_cache_hits: stats.material_instance_cache_hits,
            skipped_unchanged_failures: stats.skipped_unchanged_failures,
        },
        compiled_diagnostics,
        handled_ids,
        asset_changes,
    })
}

/// The engine passes authored surface materials compose with, or `None` for a
/// project without the package that owns them.
#[cfg(feature = "acacia-rendering3d")]
fn surface_shader_contracts(has_surface_passes: bool) -> Option<SurfaceShaderContracts> {
    use acacia_material::shader_registry::surface_shader_contract;
    use acacia_material::surface_variants::SurfaceShaderKind;

    has_surface_passes.then(|| SurfaceShaderContracts {
        pbr: surface_shader_contract(SurfaceShaderKind::Pbr),
        unlit: surface_shader_contract(SurfaceShaderKind::Unlit),
    })
}

/// An importer built without the package that owns the surface passes.
#[cfg(not(feature = "acacia-rendering3d"))]
fn surface_shader_contracts(_has_surface_passes: bool) -> Option<SurfaceShaderContracts> {
    None
}

fn compute_stamp_for_entries(
    backends: &[ShaderBackend],
    allow_compute: bool,
    include_editor_only: bool,
    surface_contracts: Option<&SurfaceShaderContracts>,
    entries: &[CollectedMaterialEntry],
) -> Result<[u8; 32], String> {
    let stamp_inputs: Vec<(AssetId, &str, [u8; 32])> = entries
        .iter()
        .map(|entry| {
            (
                entry.asset_id,
                entry.virtual_path.as_str(),
                digest_to_bytes(&entry.raw_sha256),
            )
        })
        .collect();
    project_material_compiler_stamp(
        backends,
        allow_compute,
        include_editor_only,
        surface_contracts,
        &stamp_inputs,
    )
    .map_err(|error| error.to_string())
}

fn compiled_state_matches_stamp(
    manifest: &ImportManifest,
    entries: &[CollectedMaterialEntry],
    backends: &[ShaderBackend],
    compilation_stamp: &Sha256Digest,
    object_valid: impl Fn(&Sha256Digest) -> bool,
) -> bool {
    let Some(library) = manifest.shader_library() else {
        return false;
    };
    if &library.compilation_stamp != compilation_stamp {
        return false;
    }
    if library.backends != sorted_backend_names(backends) {
        return false;
    }
    if !object_valid(&library.object_sha256) {
        return false;
    }

    let expected: BTreeMap<uuid::Uuid, &str> = entries
        .iter()
        .map(|entry| (entry.asset_id.value(), entry.type_name.as_str()))
        .collect();
    let mut seen = 0usize;
    for compiled in manifest.compiled_outputs() {
        let Some(&expected_type) = expected.get(&compiled.asset_id.value()) else {
            return false;
        };
        if compiled.type_name != expected_type {
            return false;
        }
        match &compiled.state {
            CompiledOutputState::Ready { object_sha256, .. } => {
                if !object_valid(object_sha256) {
                    return false;
                }
            }
            CompiledOutputState::Failed {
                last_good: Some(last_good),
                ..
            } => {
                if !object_valid(&last_good.object_sha256) {
                    return false;
                }
            }
            CompiledOutputState::BuildOnly { .. } | CompiledOutputState::Failed { last_good: None, .. } => {}
        }
        seen += 1;
    }
    seen == expected.len()
}

struct LoadedMaterialInputs {
    shaders: Vec<ProjectShaderInput>,
    material_shaders: Vec<ProjectMaterialInput>,
    material_instances: Vec<ProjectMaterialInput>,
}

fn read_material_inputs(
    entries: &[CollectedMaterialEntry],
    read_raw: impl Fn(&CollectedMaterialEntry) -> Result<Vec<u8>, AssetRegistryError>,
) -> Result<LoadedMaterialInputs, AssetRegistryError> {
    let mut shaders = Vec::new();
    let mut material_shaders = Vec::new();
    let mut material_instances = Vec::new();

    for entry in entries {
        let raw_bytes = read_raw(entry)?;
        let raw_sha256 = digest_to_bytes(&entry.raw_sha256);
        match entry.type_name.as_str() {
            SHADER_TYPE_NAME => {
                let source = String::from_utf8(raw_bytes).map_err(|error| {
                    AssetRegistryError::Import(format!(
                        "shader asset '{}' ({}) is not valid UTF-8: {error}",
                        entry.virtual_path, entry.asset_id
                    ))
                })?;
                shaders.push(ProjectShaderInput {
                    asset_id: entry.asset_id,
                    virtual_path: entry.virtual_path.clone(),
                    source_sha256: raw_sha256,
                    source,
                });
            }
            MATERIAL_SHADER_TYPE_NAME => {
                material_shaders.push(ProjectMaterialInput {
                    asset_id: entry.asset_id,
                    virtual_path: entry.virtual_path.clone(),
                    raw_sha256,
                    raw_bytes,
                });
            }
            MATERIAL_INSTANCE_TYPE_NAME => {
                material_instances.push(ProjectMaterialInput {
                    asset_id: entry.asset_id,
                    virtual_path: entry.virtual_path.clone(),
                    raw_sha256,
                    raw_bytes,
                });
            }
            _ => {}
        }
    }

    Ok(LoadedMaterialInputs {
        shaders,
        material_shaders,
        material_instances,
    })
}

fn build_previous_state(
    previous_manifest: Option<&ImportManifest>,
    write: &ProjectImportWrite,
) -> PreviousProjectMaterialState {
    let mut state = PreviousProjectMaterialState::default();
    let Some(previous_manifest) = previous_manifest else {
        return state;
    };

    let previous_library = previous_manifest
        .shader_library()
        .and_then(|lib| read_verified_object(&write.object_path(&lib.object_sha256), &lib.object_sha256).ok())
        .and_then(|bytes| ShaderLibrary::decode(&bytes).ok());

    for compiled in previous_manifest.compiled_outputs() {
        match &compiled.state {
            CompiledOutputState::Ready {
                object_sha256,
                dependencies,
                input_sha256,
            } => {
                insert_previous_good(
                    &mut state,
                    compiled,
                    digest_to_bytes(input_sha256),
                    object_sha256,
                    dependencies,
                    previous_library.as_ref(),
                    write,
                );
            }
            CompiledOutputState::Failed {
                source_path,
                message,
                input_sha256,
                last_good,
            } => {
                state.failed_inputs.insert(
                    compiled.asset_id,
                    PreviousFailedInput {
                        input_sha256: digest_to_bytes(input_sha256),
                        source_path: source_path.clone(),
                        message: message.clone(),
                    },
                );
                if let Some(last_good) = last_good {
                    insert_previous_good(
                        &mut state,
                        compiled,
                        [0u8; 32],
                        &last_good.object_sha256,
                        &last_good.dependencies,
                        previous_library.as_ref(),
                        write,
                    );
                }
            }
            CompiledOutputState::BuildOnly { .. } => {}
        }
    }
    state
}

fn insert_previous_good(
    state: &mut PreviousProjectMaterialState,
    compiled: &CompiledOutput,
    input_sha256: [u8; 32],
    object_sha256: &Sha256Digest,
    dependencies: &[AssetId],
    previous_library: Option<&ShaderLibrary>,
    write: &ProjectImportWrite,
) {
    let Ok(bytes) = read_verified_object(&write.object_path(object_sha256), object_sha256) else {
        return;
    };
    let asset_id = compiled.asset_id;
    match compiled.type_name.as_str() {
        SHADER_TYPE_NAME => {
            let key = VariantKey::new(format!("project://{asset_id}"), Default::default());
            let packages: BTreeMap<_, _> = previous_library
                .into_iter()
                .flat_map(ShaderLibrary::iter)
                .filter(|(variant, _)| variant.shader == key.shader)
                .map(|(variant, package)| (variant.clone(), package.clone()))
                .collect();
            let interface_digest = packages
                .get(&key)
                .and_then(|pkg| pkg.artifacts().first())
                .map(|artifact| artifact.interface_digest)
                .unwrap_or([0u8; 32]);
            state.shaders.insert(
                asset_id,
                PreviousCompiledShader {
                    asset_id,
                    input_sha256,
                    interface_digest,
                    shader_bytes: bytes,
                    packages,
                },
            );
        }
        MATERIAL_SHADER_TYPE_NAME => {
            state.material_shaders.insert(
                asset_id,
                PreviousCompiledMaterial {
                    asset_id,
                    input_sha256,
                    compiled_bytes: bytes,
                    dependencies: dependencies.to_vec(),
                },
            );
        }
        MATERIAL_INSTANCE_TYPE_NAME => {
            state.material_instances.insert(
                asset_id,
                PreviousCompiledMaterial {
                    asset_id,
                    input_sha256,
                    compiled_bytes: bytes,
                    dependencies: dependencies.to_vec(),
                },
            );
        }
        _ => {}
    }
}

fn stage_compiled_outputs(
    write: &ProjectImportWrite,
    previous_manifest: Option<&ImportManifest>,
    entries: &[CollectedMaterialEntry],
    outputs: &HashMap<AssetId, CompiledAssetOutput>,
    library_bytes: &[u8],
) -> Result<(Vec<CompiledOutput>, Sha256Digest), AssetRegistryError> {
    let savepoint = write.begin_savepoint()?;
    let mut staged_paths = Vec::new();
    let mut ready_positions: HashMap<AssetId, usize> = HashMap::new();

    for entry in entries {
        let Some(CompiledAssetOutput::Ready { bytes, .. }) = outputs.get(&entry.asset_id) else {
            continue;
        };
        let path = savepoint.output_dir().join(format!("compiled-{}.bin", entry.asset_id));
        fs::write(&path, bytes)?;
        ready_positions.insert(entry.asset_id, staged_paths.len());
        staged_paths.push(path);
    }

    let library_path = savepoint.output_dir().join("shaders.acsl");
    fs::write(&library_path, library_bytes)?;
    let library_index = staged_paths.len();
    staged_paths.push(library_path);

    let prepared = savepoint.prepare(&staged_paths)?;
    let digests: Vec<Sha256Digest> = prepared
        .outputs()
        .map(|output| output.object_sha256().clone())
        .collect();
    write.publish_savepoint(prepared)?;

    let mut compiled_outputs = Vec::with_capacity(entries.len());
    for entry in entries {
        let output = outputs.get(&entry.asset_id).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "Stage 2 compiler omitted output for '{}' ({})",
                entry.virtual_path, entry.asset_id
            ))
        })?;
        let state = match output {
            CompiledAssetOutput::Ready {
                dependencies,
                input_sha256,
                ..
            } => {
                let index = ready_positions[&entry.asset_id];
                CompiledOutputState::Ready {
                    object_sha256: digests[index].clone(),
                    dependencies: dependencies.clone(),
                    input_sha256: Sha256Digest::from_bytes(*input_sha256),
                }
            }
            CompiledAssetOutput::BuildOnly { input_sha256 } => CompiledOutputState::BuildOnly {
                input_sha256: Sha256Digest::from_bytes(*input_sha256),
            },
            CompiledAssetOutput::Failed {
                source_path,
                message,
                input_sha256,
                keep_last_good,
            } => CompiledOutputState::Failed {
                source_path: source_path.clone(),
                message: message.clone(),
                input_sha256: Sha256Digest::from_bytes(*input_sha256),
                last_good: if *keep_last_good {
                    previous_last_good(previous_manifest, entry.asset_id)
                } else {
                    None
                },
            },
        };
        compiled_outputs.push(CompiledOutput {
            asset_id: entry.asset_id,
            type_name: entry.type_name.clone(),
            state,
        });
    }

    Ok((compiled_outputs, digests[library_index].clone()))
}

fn previous_last_good(previous_manifest: Option<&ImportManifest>, asset_id: AssetId) -> Option<CompiledArtifactRef> {
    let compiled = previous_manifest?.compiled_output(asset_id)?;
    match &compiled.state {
        CompiledOutputState::Ready {
            object_sha256,
            dependencies,
            ..
        } => Some(CompiledArtifactRef {
            object_sha256: object_sha256.clone(),
            dependencies: dependencies.clone(),
        }),
        CompiledOutputState::Failed { last_good, .. } => last_good.clone(),
        CompiledOutputState::BuildOnly { .. } => None,
    }
}

fn sorted_backend_names(backends: &[ShaderBackend]) -> Vec<String> {
    let mut names: Vec<String> = backends.iter().map(|backend| backend.name().to_owned()).collect();
    names.sort();
    names.dedup();
    names
}

fn pipeline_object_is_valid(pipeline: &ImportPipeline, digest: &Sha256Digest) -> bool {
    let Some(path) = pipeline
        .write
        .as_ref()
        .map(|write| write.object_path(digest))
        .or_else(|| pipeline.snapshot.as_ref().map(|snapshot| snapshot.object_path(digest)))
    else {
        return false;
    };
    unchanged_object_is_valid(pipeline, &path, digest)
}

/// [`object_is_valid`] for the check of a project, which reads an object only
/// when its metadata does not vouch for the hash already known.
fn unchanged_object_is_valid(pipeline: &ImportPipeline, path: &Path, expected: &Sha256Digest) -> bool {
    let hashes = pipeline.importer_registry.source_hashes();
    fs::File::open(path)
        .and_then(|file| hashes.hash_object(&pipeline.project_root, path, &file))
        .is_ok_and(|actual| &actual == expected)
}

fn object_is_valid(path: &Path, expected: &Sha256Digest) -> bool {
    hash_file(path).is_ok_and(|actual| &actual == expected)
}

fn read_verified_object(path: &Path, expected: &Sha256Digest) -> Result<Vec<u8>, AssetRegistryError> {
    let bytes = fs::read(path)?;
    let actual = hash_bytes(&bytes);
    if &actual != expected {
        return Err(AssetRegistryError::Import(format!(
            "project import object {} did not match expected digest {}",
            path.display(),
            expected
        )));
    }
    Ok(bytes)
}

fn digest_to_bytes(digest: &Sha256Digest) -> [u8; 32] {
    let hex = digest.as_str().as_bytes();
    let mut bytes = [0u8; 32];
    for (index, slot) in bytes.iter_mut().enumerate() {
        let hi = hex_nibble(hex[index * 2]);
        let lo = hex_nibble(hex[index * 2 + 1]);
        *slot = (hi << 4) | lo;
    }
    bytes
}

fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => unreachable!("Sha256Digest guarantees canonical lowercase hexadecimal"),
    }
}
