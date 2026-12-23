//! Project `.wgsl` preprocessing, caching, parallel backend compilation, and
//! compatible last-good preservation.

use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use acacia_core::{AssetId, ShaderBackend};
use acacia_gpu::ShaderArtifactPackage;
use acacia_rhi::ShaderDescriptor;
use acacia_shader::{ShaderLibrary, VariantKey};
use acacia_shader_aot::{
    PUBLIC_SHADER_IMPORT_PREFIX, ProjectShaderSource, ShaderLibraryBuildError, compile_prepared_variant,
    compiler_fingerprint, compose_project_shader, prepare_variant, preprocess_project_shader,
    project_shader_abi_digest, sha256_hash_field, shader_asset_for_variant,
};
use sha2::{Digest, Sha256};

use super::cache::{
    CachedShaderUnit, backend_id, load_shader_unit, save_shader_unit, shader_unit_key, shader_variant_key,
};
use super::{
    AssetFailure, CompiledAssetOutput, PreviousProjectMaterialState, ProjectMaterialCompileRequest,
    ProjectMaterialCompileStats, ProjectShaderInput,
};

pub(super) enum ShaderCompileState {
    Ready {
        composed_wgsl_sha256: [u8; 32],
        interface_digest: [u8; 32],
        source: ProjectShaderSource,
    },
    BuildOnly {
        composed_wgsl_sha256: [u8; 32],
    },
    Failed {
        virtual_path: String,
        input_sha256: [u8; 32],
    },
}

pub(super) struct CompiledShadersStage {
    pub imports: BTreeMap<String, String>,
    pub states: HashMap<AssetId, ShaderCompileState>,
    pub active_interface_digests: HashMap<AssetId, [u8; 32]>,
    pub shader_library: ShaderLibrary,
}

struct DirtyShaderTask {
    asset_id: AssetId,
    virtual_path: String,
    source: ProjectShaderSource,
    variant_key: VariantKey,
    composed_wgsl: String,
    composed_wgsl_sha256: [u8; 32],
    input_sha256: [u8; 32],
    cached_packages: Vec<(ShaderBackend, ShaderArtifactPackage)>,
    missed_backends: Vec<ShaderBackend>,
}

enum DirtyTaskOutcome {
    Ready {
        interface_digest: [u8; 32],
        shader_bytes: Vec<u8>,
        package: ShaderArtifactPackage,
        compiled_backends: usize,
        cached_backends: usize,
    },
    BuildOnly,
    Failed {
        message: String,
    },
}

pub(super) fn compile_project_shaders(
    request: &ProjectMaterialCompileRequest<'_>,
    sorted_backends: &[ShaderBackend],
    metal_fingerprint: Option<[u8; 32]>,
    outputs: &mut HashMap<AssetId, CompiledAssetOutput>,
    failures: &mut Vec<AssetFailure>,
    stats: &mut ProjectMaterialCompileStats,
) -> Result<CompiledShadersStage, ShaderLibraryBuildError> {
    let mut ordered: Vec<&ProjectShaderInput> = request.shaders.iter().collect();
    ordered.sort_by_key(|shader| shader.asset_id.value());

    let mut imports = BTreeMap::new();
    for shader in &ordered {
        if !shader.virtual_path.starts_with(PUBLIC_SHADER_IMPORT_PREFIX) {
            imports.insert(shader.virtual_path.clone(), shader.source.clone());
        }
    }

    let mut states = HashMap::new();
    let mut active_interface_digests = HashMap::new();
    let mut shader_library = ShaderLibrary::new();
    let mut dirty_tasks = Vec::new();

    let compiler_fp = compiler_fingerprint();
    let abi_digest = project_shader_abi_digest();

    for shader in ordered {
        acacia_process_supervisor::check_cancellation(
            "compile project shaders",
            request.deadline,
            request.should_cancel,
        )?;
        let variant_key = shader_variant_key(shader.asset_id);
        let source = ProjectShaderSource {
            library_key: variant_key.shader.clone(),
            virtual_path: shader.virtual_path.clone(),
            source: shader.source.clone(),
        };

        let preprocessed = match preprocess_project_shader(&source, &imports) {
            Ok(output) => output,
            Err(error) => {
                let error_text = error.to_string();
                let input_sha256 = hash_shader_preprocess_failure(
                    compiler_fp,
                    abi_digest,
                    &variant_key.shader,
                    &shader.virtual_path,
                    shader.source_sha256,
                    &error_text,
                );
                let message = match unchanged_failure_message(request, shader.asset_id, input_sha256) {
                    Some(previous_message) => {
                        stats.skipped_unchanged_failures += 1;
                        previous_message
                    }
                    None => error_text,
                };
                record_shader_failure(
                    shader.asset_id,
                    &shader.virtual_path,
                    message,
                    input_sha256,
                    request,
                    sorted_backends,
                    outputs,
                    failures,
                    &mut states,
                    &mut active_interface_digests,
                    &mut shader_library,
                )?;
                continue;
            }
        };

        let composed_wgsl_sha256: [u8; 32] = Sha256::digest(preprocessed.wgsl.as_bytes()).into();
        let input_sha256 = hash_shader_effective_input(
            compiler_fp,
            abi_digest,
            sorted_backends,
            metal_fingerprint,
            request.allow_compute,
            &variant_key.shader,
            &shader.virtual_path,
            composed_wgsl_sha256,
        );

        if let Some(previous_message) = unchanged_failure_message(request, shader.asset_id, input_sha256) {
            stats.skipped_unchanged_failures += 1;
            record_shader_failure(
                shader.asset_id,
                &shader.virtual_path,
                previous_message,
                input_sha256,
                request,
                sorted_backends,
                outputs,
                failures,
                &mut states,
                &mut active_interface_digests,
                &mut shader_library,
            )?;
            continue;
        }

        let lookup = lookup_cached_shader_backends(
            request.cache_dir,
            &variant_key,
            preprocessed.wgsl.as_bytes(),
            sorted_backends,
            metal_fingerprint,
        );

        match lookup {
            CacheLookup::AllBuildOnly => {
                outputs.insert(shader.asset_id, CompiledAssetOutput::BuildOnly { input_sha256 });
                states.insert(shader.asset_id, ShaderCompileState::BuildOnly { composed_wgsl_sha256 });
            }
            CacheLookup::AllRuntime {
                interface_digest,
                shader_bytes,
                packages,
            } => {
                if let Some(message) = check_compute_allowed(
                    &shader_bytes,
                    &variant_key.shader,
                    &shader.virtual_path,
                    request.allow_compute,
                )? {
                    record_shader_failure(
                        shader.asset_id,
                        &shader.virtual_path,
                        message,
                        input_sha256,
                        request,
                        sorted_backends,
                        outputs,
                        failures,
                        &mut states,
                        &mut active_interface_digests,
                        &mut shader_library,
                    )?;
                    continue;
                }
                let combined =
                    combine_single_backend_packages(&variant_key, &packages).map_err(ShaderLibraryBuildError::Build)?;
                shader_library
                    .insert(variant_key, combined)
                    .map_err(|error| ShaderLibraryBuildError::Build(error.to_string()))?;
                stats.shader_backend_cache_hits += sorted_backends.len();
                outputs.insert(
                    shader.asset_id,
                    CompiledAssetOutput::Ready {
                        bytes: shader_bytes,
                        dependencies: Vec::new(),
                        input_sha256,
                    },
                );
                active_interface_digests.insert(shader.asset_id, interface_digest);
                states.insert(
                    shader.asset_id,
                    ShaderCompileState::Ready {
                        composed_wgsl_sha256,
                        interface_digest,
                        source,
                    },
                );
            }
            CacheLookup::NeedsCompile {
                cached_packages,
                missed_backends,
            } => {
                dirty_tasks.push(DirtyShaderTask {
                    asset_id: shader.asset_id,
                    virtual_path: shader.virtual_path.clone(),
                    source,
                    variant_key,
                    composed_wgsl: preprocessed.wgsl,
                    composed_wgsl_sha256,
                    input_sha256,
                    cached_packages,
                    missed_backends,
                });
            }
        }
    }

    let task_results = execute_dirty_shader_tasks(
        &dirty_tasks,
        &imports,
        request.cache_dir,
        request.allow_compute,
        metal_fingerprint,
        request.deadline,
        request.should_cancel,
    )?;

    for (task, outcome) in dirty_tasks.into_iter().zip(task_results) {
        match outcome {
            DirtyTaskOutcome::Ready {
                interface_digest,
                shader_bytes,
                package,
                compiled_backends,
                cached_backends,
            } => {
                shader_library
                    .insert(task.variant_key, package)
                    .map_err(|error| ShaderLibraryBuildError::Build(error.to_string()))?;
                stats.shader_backend_compiles += compiled_backends;
                stats.shader_backend_cache_hits += cached_backends;
                outputs.insert(
                    task.asset_id,
                    CompiledAssetOutput::Ready {
                        bytes: shader_bytes,
                        dependencies: Vec::new(),
                        input_sha256: task.input_sha256,
                    },
                );
                active_interface_digests.insert(task.asset_id, interface_digest);
                states.insert(
                    task.asset_id,
                    ShaderCompileState::Ready {
                        composed_wgsl_sha256: task.composed_wgsl_sha256,
                        interface_digest,
                        source: task.source,
                    },
                );
            }
            DirtyTaskOutcome::BuildOnly => {
                outputs.insert(
                    task.asset_id,
                    CompiledAssetOutput::BuildOnly {
                        input_sha256: task.input_sha256,
                    },
                );
                states.insert(
                    task.asset_id,
                    ShaderCompileState::BuildOnly {
                        composed_wgsl_sha256: task.composed_wgsl_sha256,
                    },
                );
            }
            DirtyTaskOutcome::Failed { message } => {
                record_shader_failure(
                    task.asset_id,
                    &task.virtual_path,
                    message,
                    task.input_sha256,
                    request,
                    sorted_backends,
                    outputs,
                    failures,
                    &mut states,
                    &mut active_interface_digests,
                    &mut shader_library,
                )?;
            }
        }
    }

    Ok(CompiledShadersStage {
        imports,
        states,
        active_interface_digests,
        shader_library,
    })
}

enum CacheLookup {
    AllBuildOnly,
    AllRuntime {
        interface_digest: [u8; 32],
        shader_bytes: Vec<u8>,
        packages: Vec<(ShaderBackend, ShaderArtifactPackage)>,
    },
    NeedsCompile {
        cached_packages: Vec<(ShaderBackend, ShaderArtifactPackage)>,
        missed_backends: Vec<ShaderBackend>,
    },
}

fn lookup_cached_shader_backends(
    cache_dir: &Path,
    variant_key: &VariantKey,
    composed_wgsl: &[u8],
    sorted_backends: &[ShaderBackend],
    metal_fingerprint: Option<[u8; 32]>,
) -> CacheLookup {
    let mut build_only_hits = 0usize;
    let mut runtime_digest: Option<[u8; 32]> = None;
    let mut runtime_shader_bytes: Option<Vec<u8>> = None;
    let mut cached_packages = Vec::new();
    let mut missed_backends = Vec::new();
    let mut inconsistent = false;

    for &backend in sorted_backends {
        let key = shader_unit_key(&variant_key.shader, composed_wgsl, backend, metal_fingerprint);
        match load_shader_unit(cache_dir, key, variant_key, backend) {
            Some(CachedShaderUnit::BuildOnly { .. }) => {
                if !cached_packages.is_empty() {
                    inconsistent = true;
                    break;
                }
                build_only_hits += 1;
            }
            Some(CachedShaderUnit::Runtime {
                interface_digest,
                shader_bytes,
                package,
            }) => {
                if build_only_hits > 0 {
                    inconsistent = true;
                    break;
                }
                match (&runtime_digest, &runtime_shader_bytes) {
                    (Some(existing_digest), Some(existing_bytes))
                        if *existing_digest != interface_digest || existing_bytes != &shader_bytes =>
                    {
                        inconsistent = true;
                        break;
                    }
                    _ => {
                        runtime_digest = Some(interface_digest);
                        runtime_shader_bytes = Some(shader_bytes);
                        cached_packages.push((backend, package));
                    }
                }
            }
            None => missed_backends.push(backend),
        }
    }

    if inconsistent {
        return CacheLookup::NeedsCompile {
            cached_packages: Vec::new(),
            missed_backends: sorted_backends.to_vec(),
        };
    }
    if missed_backends.is_empty() {
        if build_only_hits == sorted_backends.len() {
            return CacheLookup::AllBuildOnly;
        }
        if let (Some(interface_digest), Some(shader_bytes)) = (runtime_digest, runtime_shader_bytes) {
            return CacheLookup::AllRuntime {
                interface_digest,
                shader_bytes,
                packages: cached_packages,
            };
        }
    }
    CacheLookup::NeedsCompile {
        cached_packages,
        missed_backends,
    }
}

fn execute_dirty_shader_tasks(
    tasks: &[DirtyShaderTask],
    imports: &BTreeMap<String, String>,
    cache_dir: &Path,
    allow_compute: bool,
    metal_fingerprint: Option<[u8; 32]>,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<DirtyTaskOutcome>, ShaderLibraryBuildError> {
    if tasks.is_empty() {
        return Ok(Vec::new());
    }
    if tasks.len() == 1 {
        let outcome = compile_dirty_shader_task(
            &tasks[0],
            imports,
            cache_dir,
            allow_compute,
            metal_fingerprint,
            deadline,
            should_cancel,
        )?;
        return Ok(vec![outcome]);
    }

    let slots: Vec<Mutex<Option<Result<DirtyTaskOutcome, ShaderLibraryBuildError>>>> =
        (0..tasks.len()).map(|_| Mutex::new(None)).collect();
    let next_index = AtomicUsize::new(0);
    let worker_count = tasks
        .len()
        .min(std::thread::available_parallelism().map_or(1, NonZeroUsize::get));

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let next_index = &next_index;
            let slots = &slots;
            scope.spawn(move || {
                loop {
                    let index = next_index.fetch_add(1, Ordering::Relaxed);
                    if index >= tasks.len() {
                        break;
                    }
                    let result = compile_dirty_shader_task(
                        &tasks[index],
                        imports,
                        cache_dir,
                        allow_compute,
                        metal_fingerprint,
                        deadline,
                        should_cancel,
                    );
                    *slots[index].lock().expect("shader worker slot poisoned") = Some(result);
                }
            });
        }
    });

    let mut outcomes = Vec::with_capacity(tasks.len());
    for slot in slots {
        let result = slot
            .into_inner()
            .expect("shader worker slot poisoned")
            .expect("every shader task must produce a result");
        outcomes.push(result?);
    }
    Ok(outcomes)
}

fn compile_dirty_shader_task(
    task: &DirtyShaderTask,
    imports: &BTreeMap<String, String>,
    cache_dir: &Path,
    allow_compute: bool,
    metal_fingerprint: Option<[u8; 32]>,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<DirtyTaskOutcome, ShaderLibraryBuildError> {
    acacia_process_supervisor::check_cancellation("compile project shader", deadline, should_cancel)?;

    let composed = match compose_project_shader(&task.source, imports) {
        Ok(composed) => composed,
        Err(error) => {
            return Ok(DirtyTaskOutcome::Failed {
                message: error.to_string(),
            });
        }
    };
    let prepared = match prepare_variant(composed) {
        Ok(prepared) => prepared,
        Err(error) => {
            return Ok(DirtyTaskOutcome::Failed {
                message: format!("shader '{}': {error}", task.virtual_path),
            });
        }
    };
    let asset = match shader_asset_for_variant(&prepared) {
        Ok(asset) => asset,
        Err(error) => {
            return Ok(DirtyTaskOutcome::Failed {
                message: format!("shader '{}': {error}", task.virtual_path),
            });
        }
    };

    let Some(asset) = asset else {
        let unit = CachedShaderUnit::BuildOnly {
            interface_digest: prepared.interface_digest,
        };
        for &backend in &task.missed_backends {
            let key = shader_unit_key(
                &task.variant_key.shader,
                task.composed_wgsl.as_bytes(),
                backend,
                metal_fingerprint,
            );
            save_shader_unit(cache_dir, key, &task.variant_key, &unit).map_err(ShaderLibraryBuildError::Build)?;
        }
        return Ok(DirtyTaskOutcome::BuildOnly);
    };

    if acacia_shader::engine::shader_compute(&asset).is_some() && !allow_compute {
        return Ok(DirtyTaskOutcome::Failed {
            message: compute_disallowed_message(&task.variant_key.shader, &task.virtual_path),
        });
    }

    let shader_bytes = acacia_shader::engine::encode_shader(&asset)
        .map_err(|error| ShaderLibraryBuildError::Build(error.to_string()))?;

    let mut all_packages = task.cached_packages.clone();
    let cached_backends = task.cached_packages.len();
    let mut compiled_backends = 0usize;

    for &backend in &task.missed_backends {
        acacia_process_supervisor::check_cancellation("compile project shader backend", deadline, should_cancel)?;
        let single_package = match compile_prepared_variant(&prepared, &[backend], deadline, should_cancel) {
            Ok(package) => package,
            Err(ShaderLibraryBuildError::Process(error)) => {
                return Err(ShaderLibraryBuildError::Process(error));
            }
            Err(ShaderLibraryBuildError::Build(message)) => {
                if !cfg!(target_os = "macos") && backend == ShaderBackend::Metal {
                    return Err(ShaderLibraryBuildError::Build(message));
                }
                return Ok(DirtyTaskOutcome::Failed {
                    message: format!("shader '{}' ({}): {message}", task.virtual_path, backend.name()),
                });
            }
        };
        let key = shader_unit_key(
            &task.variant_key.shader,
            task.composed_wgsl.as_bytes(),
            backend,
            metal_fingerprint,
        );
        let unit = CachedShaderUnit::Runtime {
            interface_digest: prepared.interface_digest,
            shader_bytes: shader_bytes.clone(),
            package: single_package.clone(),
        };
        save_shader_unit(cache_dir, key, &task.variant_key, &unit).map_err(ShaderLibraryBuildError::Build)?;
        all_packages.push((backend, single_package));
        compiled_backends += 1;
    }

    let combined =
        combine_single_backend_packages(&task.variant_key, &all_packages).map_err(ShaderLibraryBuildError::Build)?;
    Ok(DirtyTaskOutcome::Ready {
        interface_digest: prepared.interface_digest,
        shader_bytes,
        package: combined,
        compiled_backends,
        cached_backends,
    })
}

fn check_compute_allowed(
    shader_bytes: &[u8],
    library_key: &str,
    virtual_path: &str,
    allow_compute: bool,
) -> Result<Option<String>, ShaderLibraryBuildError> {
    if allow_compute {
        return Ok(None);
    }
    let decoded = acacia_shader::engine::decode_shader(shader_bytes)
        .map_err(|error| ShaderLibraryBuildError::Build(error.to_string()))?;
    if acacia_shader::engine::shader_compute(&decoded).is_some() {
        Ok(Some(compute_disallowed_message(library_key, virtual_path)))
    } else {
        Ok(None)
    }
}

fn compute_disallowed_message(library_key: &str, virtual_path: &str) -> String {
    format!(
        "project shader '{library_key}' ('{virtual_path}') contains compute entry points \
         but the project does not enable the 'acacia-compute' engine package"
    )
}

#[allow(clippy::too_many_arguments)]
fn record_shader_failure(
    asset_id: AssetId,
    virtual_path: &str,
    message: String,
    input_sha256: [u8; 32],
    request: &ProjectMaterialCompileRequest<'_>,
    sorted_backends: &[ShaderBackend],
    outputs: &mut HashMap<AssetId, CompiledAssetOutput>,
    failures: &mut Vec<AssetFailure>,
    states: &mut HashMap<AssetId, ShaderCompileState>,
    active_interface_digests: &mut HashMap<AssetId, [u8; 32]>,
    shader_library: &mut ShaderLibrary,
) -> Result<(), ShaderLibraryBuildError> {
    let keep_last_good = if request.isolate_failures {
        restore_compatible_shader_last_good(
            asset_id,
            request.previous,
            sorted_backends,
            request.allow_compute,
            active_interface_digests,
            shader_library,
        )?
    } else {
        false
    };
    failures.push(AssetFailure {
        source_path: virtual_path.to_string(),
        message: message.clone(),
    });
    outputs.insert(
        asset_id,
        CompiledAssetOutput::Failed {
            source_path: virtual_path.to_string(),
            message,
            input_sha256,
            keep_last_good,
        },
    );
    states.insert(
        asset_id,
        ShaderCompileState::Failed {
            virtual_path: virtual_path.to_string(),
            input_sha256,
        },
    );
    Ok(())
}

fn restore_compatible_shader_last_good(
    asset_id: AssetId,
    previous: &PreviousProjectMaterialState,
    sorted_backends: &[ShaderBackend],
    allow_compute: bool,
    active_interface_digests: &mut HashMap<AssetId, [u8; 32]>,
    shader_library: &mut ShaderLibrary,
) -> Result<bool, ShaderLibraryBuildError> {
    let Some(prev) = previous.shaders.get(&asset_id) else {
        return Ok(false);
    };
    if prev.interface_digest == [0; 32] {
        return Ok(false);
    }
    let Some(prev_package) = prev.package.as_ref() else {
        return Ok(false);
    };
    let Ok(decoded_shader) = acacia_shader::engine::decode_shader(&prev.shader_bytes) else {
        return Ok(false);
    };
    let variant_key = shader_variant_key(asset_id);
    if acacia_shader::engine::shader_key(&decoded_shader) != &variant_key {
        return Ok(false);
    }
    if !allow_compute && acacia_shader::engine::shader_compute(&decoded_shader).is_some() {
        return Ok(false);
    }
    let Some(selected_package) = select_package_backends(&variant_key, prev_package, sorted_backends) else {
        return Ok(false);
    };
    shader_library
        .insert(variant_key, selected_package)
        .map_err(|error| ShaderLibraryBuildError::Build(error.to_string()))?;
    active_interface_digests.insert(asset_id, prev.interface_digest);
    Ok(true)
}

fn select_package_backends(
    variant_key: &VariantKey,
    package: &ShaderArtifactPackage,
    requested_backends: &[ShaderBackend],
) -> Option<ShaderArtifactPackage> {
    let mut descriptors = Vec::with_capacity(requested_backends.len());
    for &backend in requested_backends {
        let descriptor = package.artifact(backend_id(backend))?.clone();
        descriptors.push(descriptor);
    }
    if package.artifacts().len() == requested_backends.len() {
        return Some(package.clone());
    }
    rebuild_package_with_descriptors(variant_key, descriptors, package.entries(), package.overrides()).ok()
}

pub(super) fn combine_single_backend_packages(
    variant_key: &VariantKey,
    packages: &[(ShaderBackend, ShaderArtifactPackage)],
) -> Result<ShaderArtifactPackage, String> {
    let Some((_, first)) = packages.first() else {
        return Err("cannot combine empty shader backend package list".to_string());
    };
    if packages.len() == 1 {
        return Ok(first.clone());
    }
    let mut descriptors = Vec::with_capacity(packages.len());
    for (_, package) in packages {
        if package.artifacts().len() != 1 {
            return Err("cached shader backend package must hold exactly one artifact".to_string());
        }
        if package.entries() != first.entries() || package.overrides() != first.overrides() {
            return Err("cached shader backend packages disagree on entries or overrides".to_string());
        }
        descriptors.push(package.artifacts()[0].clone());
    }
    rebuild_package_with_descriptors(variant_key, descriptors, first.entries(), first.overrides())
}

fn rebuild_package_with_descriptors(
    variant_key: &VariantKey,
    mut descriptors: Vec<ShaderDescriptor>,
    entries: &[acacia_gpu::ShaderEntryPoint],
    overrides: &[acacia_gpu::ShaderOverride],
) -> Result<ShaderArtifactPackage, String> {
    descriptors.sort_by_key(|descriptor| descriptor.artifact.backend.value());
    let interface_digest = descriptors
        .first()
        .ok_or_else(|| "shader package has no backend artifacts".to_string())?
        .interface_digest;
    let package_digest = compute_package_digest(variant_key, interface_digest, &descriptors);
    for descriptor in &mut descriptors {
        descriptor.package_digest = package_digest;
    }
    ShaderArtifactPackage::new(descriptors, entries.to_vec(), overrides.to_vec()).map_err(|error| error.to_string())
}

fn compute_package_digest(
    variant_key: &VariantKey,
    interface_digest: [u8; 32],
    sorted_descriptors: &[ShaderDescriptor],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-shader-package");
    sha256_hash_field(&mut hasher, variant_key.shader.as_bytes());
    for define in &variant_key.defines {
        sha256_hash_field(&mut hasher, define.as_bytes());
    }
    sha256_hash_field(&mut hasher, &interface_digest);
    for descriptor in sorted_descriptors {
        sha256_hash_field(&mut hasher, &descriptor.artifact_digest);
    }
    let mut digest: [u8; 32] = hasher.finalize().into();
    if digest == [0; 32] {
        digest[0] = 1;
    }
    digest
}

fn unchanged_failure_message(
    request: &ProjectMaterialCompileRequest<'_>,
    asset_id: AssetId,
    input_sha256: [u8; 32],
) -> Option<String> {
    if !request.isolate_failures {
        return None;
    }
    request
        .previous
        .failed_inputs
        .get(&asset_id)
        .filter(|previous| previous.input_sha256 == input_sha256)
        .map(|previous| previous.message.clone())
}

#[allow(clippy::too_many_arguments)]
fn hash_shader_effective_input(
    compiler_fp: [u8; 32],
    abi_digest: [u8; 32],
    sorted_backends: &[ShaderBackend],
    metal_fingerprint: Option<[u8; 32]>,
    allow_compute: bool,
    library_key: &str,
    virtual_path: &str,
    composed_wgsl_sha256: [u8; 32],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-shader-effective-input-v1");
    sha256_hash_field(&mut hasher, &compiler_fp);
    sha256_hash_field(&mut hasher, &abi_digest);
    sha256_hash_field(&mut hasher, &(sorted_backends.len() as u64).to_le_bytes());
    for backend in sorted_backends {
        sha256_hash_field(&mut hasher, backend.name().as_bytes());
    }
    if let Some(metal_fp) = metal_fingerprint {
        sha256_hash_field(&mut hasher, &metal_fp);
    }
    sha256_hash_field(&mut hasher, &[u8::from(allow_compute)]);
    sha256_hash_field(&mut hasher, library_key.as_bytes());
    sha256_hash_field(&mut hasher, virtual_path.as_bytes());
    sha256_hash_field(&mut hasher, &composed_wgsl_sha256);
    hasher.finalize().into()
}

fn hash_shader_preprocess_failure(
    compiler_fp: [u8; 32],
    abi_digest: [u8; 32],
    library_key: &str,
    virtual_path: &str,
    source_sha256: [u8; 32],
    error: &str,
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-shader-preprocess-failure-v1");
    sha256_hash_field(&mut hasher, &compiler_fp);
    sha256_hash_field(&mut hasher, &abi_digest);
    sha256_hash_field(&mut hasher, library_key.as_bytes());
    sha256_hash_field(&mut hasher, virtual_path.as_bytes());
    sha256_hash_field(&mut hasher, &source_sha256);
    sha256_hash_field(&mut hasher, error.as_bytes());
    hasher.finalize().into()
}
