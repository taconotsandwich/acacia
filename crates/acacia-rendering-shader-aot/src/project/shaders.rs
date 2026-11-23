//! Project `.wgsl` preprocessing, caching, parallel backend compilation, and
//! compatible last-good preservation.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use acacia_core::{AssetId, ShaderBackend};
use acacia_gpu::ShaderArtifactPackage;
use acacia_rhi::ShaderDescriptor;
use acacia_shader::{Shader, ShaderLibrary, VariantKey};
use acacia_shader_aot::{
    PUBLIC_SHADER_IMPORT_PREFIX, PreparedVariant, ProjectShaderError, ProjectShaderSource, ShaderLibraryBuildError,
    compile_prepared_variant, compiler_fingerprint, compose_project_shader_variant, prepare_variant,
    preprocess_project_shader, project_shader_abi_digest, sha256_hash_field, shader_asset_for_variant,
    validate_surface_material_layout,
};
use sha2::{Digest, Sha256};

use crate::surfaces::{SurfaceProviders, program_digest};

use super::cache::{
    CachedShaderUnit, backend_id, load_shader_unit, save_shader_unit, shader_unit_key, shader_variant_key,
};
use super::{
    AssetFailure, CompiledAssetOutput, PreviousProjectMaterialState, ProjectMaterialCompileRequest,
    ProjectMaterialCompileStats, ProjectShaderInput,
};

type DefineSets = &'static [&'static [&'static str]];

/// A shader whose variants cannot be told, because it has no valid contract.
const NO_DEFINE_SETS: DefineSets = &[];

pub(super) enum ShaderCompileState {
    Ready {
        program_digest: [u8; 32],
        interface_digest: [u8; 32],
        source: Box<ProjectShaderSource>,
    },
    BuildOnly {
        program_digest: [u8; 32],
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

/// One project shader and the keys of the variants it bakes, the plain one
/// first.
struct ShaderProgram {
    source: ProjectShaderSource,
    variants: Vec<VariantKey>,
    digest: [u8; 32],
}

impl ShaderProgram {
    fn preprocess(source: ProjectShaderSource, imports: &BTreeMap<String, String>) -> Result<Self, ProjectShaderError> {
        let mut variants = Vec::with_capacity(source.define_sets().len());
        for defines in source.define_sets() {
            let key = VariantKey::new(source.library_key.clone(), owned_defines(defines));
            let output = preprocess_project_shader(&source, imports, &key.defines)?;
            variants.push((key, Sha256::digest(output.wgsl.as_bytes()).into()));
        }
        let digest = program_digest(source.surface.as_ref(), &variants);
        Ok(Self {
            source,
            variants: variants.into_iter().map(|(key, _)| key).collect(),
            digest,
        })
    }
}

fn owned_defines(defines: &[&str]) -> BTreeSet<String> {
    defines.iter().map(|define| (*define).to_owned()).collect()
}

/// What the disk cache holds of one variant.
struct CachedVariant {
    packages: Vec<(ShaderBackend, ShaderArtifactPackage)>,
    missed_backends: Vec<ShaderBackend>,
}

struct DirtyShaderTask {
    asset_id: AssetId,
    program: ShaderProgram,
    input_sha256: [u8; 32],
    /// One entry per variant of `program`.
    cached: Vec<CachedVariant>,
}

/// What every dirty shader compiles against.
struct CompileContext<'a> {
    imports: &'a BTreeMap<String, String>,
    cache_dir: &'a Path,
    allow_compute: bool,
    metal_fingerprint: Option<[u8; 32]>,
    deadline: Option<Instant>,
    should_cancel: &'a (dyn Fn() -> bool + Send + Sync),
}

struct PreparedProgramVariant {
    prepared: PreparedVariant,
    asset: Option<Shader>,
}

enum DirtyTaskOutcome {
    Ready {
        interface_digest: [u8; 32],
        shader_bytes: Vec<u8>,
        packages: Vec<(VariantKey, ShaderArtifactPackage)>,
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
    surfaces: &SurfaceProviders,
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

    let mut stage = CompiledShadersStage {
        imports,
        states: HashMap::new(),
        active_interface_digests: HashMap::new(),
        shader_library: ShaderLibrary::new(),
    };
    let mut dirty_tasks = Vec::new();

    let compiler_fp = compiler_fingerprint();
    let abi_digest = project_shader_abi_digest();

    for shader in ordered {
        acacia_process_supervisor::check_cancellation(
            "compile project shaders",
            request.deadline,
            request.should_cancel,
        )?;
        let library_key = shader_variant_key(shader.asset_id).shader;
        let preprocessed = match surfaces.contract(shader.asset_id) {
            Ok(surface) => {
                let source = ProjectShaderSource {
                    surface,
                    library_key: library_key.clone(),
                    virtual_path: shader.virtual_path.clone(),
                    source: shader.source.clone(),
                };
                let define_sets = source.define_sets();
                ShaderProgram::preprocess(source, &stage.imports).map_err(|error| (error.to_string(), define_sets))
            }
            Err(error) => Err((error.to_string(), NO_DEFINE_SETS)),
        };
        let program = match preprocessed {
            Ok(program) => program,
            Err((error_text, define_sets)) => {
                let input_sha256 = hash_shader_preprocess_failure(
                    compiler_fp,
                    abi_digest,
                    &library_key,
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
                    define_sets,
                    message,
                    input_sha256,
                    request,
                    sorted_backends,
                    outputs,
                    failures,
                    &mut stage,
                )?;
                continue;
            }
        };

        let input_sha256 = hash_shader_effective_input(
            compiler_fp,
            abi_digest,
            sorted_backends,
            metal_fingerprint,
            request.allow_compute,
            &library_key,
            &shader.virtual_path,
            program.digest,
        );

        if let Some(previous_message) = unchanged_failure_message(request, shader.asset_id, input_sha256) {
            stats.skipped_unchanged_failures += 1;
            record_shader_failure(
                shader.asset_id,
                &shader.virtual_path,
                program.source.define_sets(),
                previous_message,
                input_sha256,
                request,
                sorted_backends,
                outputs,
                failures,
                &mut stage,
            )?;
            continue;
        }

        match lookup_cached_program(request.cache_dir, &program, sorted_backends, metal_fingerprint) {
            ProgramLookup::BuildOnly => {
                outputs.insert(shader.asset_id, CompiledAssetOutput::BuildOnly { input_sha256 });
                stage.states.insert(
                    shader.asset_id,
                    ShaderCompileState::BuildOnly {
                        program_digest: program.digest,
                    },
                );
            }
            ProgramLookup::Runtime {
                interface_digest,
                shader_bytes,
                packages,
            } => {
                if let Some(message) =
                    check_compute_allowed(&shader_bytes, &library_key, &shader.virtual_path, request.allow_compute)?
                {
                    record_shader_failure(
                        shader.asset_id,
                        &shader.virtual_path,
                        program.source.define_sets(),
                        message,
                        input_sha256,
                        request,
                        sorted_backends,
                        outputs,
                        failures,
                        &mut stage,
                    )?;
                    continue;
                }
                stats.shader_backend_cache_hits += packages.iter().map(|cached| cached.len()).sum::<usize>();
                let packages = combine_program_packages(&program, &packages)?;
                stage.record_ready(
                    shader.asset_id,
                    program,
                    input_sha256,
                    interface_digest,
                    shader_bytes,
                    packages,
                    outputs,
                )?;
            }
            ProgramLookup::NeedsCompile { cached } => {
                dirty_tasks.push(DirtyShaderTask {
                    asset_id: shader.asset_id,
                    program,
                    input_sha256,
                    cached,
                });
            }
        }
    }

    let task_results = execute_dirty_shader_tasks(
        &dirty_tasks,
        &CompileContext {
            imports: &stage.imports,
            cache_dir: request.cache_dir,
            allow_compute: request.allow_compute,
            metal_fingerprint,
            deadline: request.deadline,
            should_cancel: request.should_cancel,
        },
    )?;

    for (task, outcome) in dirty_tasks.into_iter().zip(task_results) {
        match outcome {
            DirtyTaskOutcome::Ready {
                interface_digest,
                shader_bytes,
                packages,
                compiled_backends,
                cached_backends,
            } => {
                stats.shader_backend_compiles += compiled_backends;
                stats.shader_backend_cache_hits += cached_backends;
                stage.record_ready(
                    task.asset_id,
                    task.program,
                    task.input_sha256,
                    interface_digest,
                    shader_bytes,
                    packages,
                    outputs,
                )?;
            }
            DirtyTaskOutcome::BuildOnly => {
                outputs.insert(
                    task.asset_id,
                    CompiledAssetOutput::BuildOnly {
                        input_sha256: task.input_sha256,
                    },
                );
                stage.states.insert(
                    task.asset_id,
                    ShaderCompileState::BuildOnly {
                        program_digest: task.program.digest,
                    },
                );
            }
            DirtyTaskOutcome::Failed { message } => {
                record_shader_failure(
                    task.asset_id,
                    &task.program.source.virtual_path,
                    task.program.source.define_sets(),
                    message,
                    task.input_sha256,
                    request,
                    sorted_backends,
                    outputs,
                    failures,
                    &mut stage,
                )?;
            }
        }
    }

    Ok(stage)
}

impl CompiledShadersStage {
    #[allow(clippy::too_many_arguments)]
    fn record_ready(
        &mut self,
        asset_id: AssetId,
        program: ShaderProgram,
        input_sha256: [u8; 32],
        interface_digest: [u8; 32],
        shader_bytes: Vec<u8>,
        packages: Vec<(VariantKey, ShaderArtifactPackage)>,
        outputs: &mut HashMap<AssetId, CompiledAssetOutput>,
    ) -> Result<(), ShaderLibraryBuildError> {
        for (key, package) in packages {
            self.shader_library
                .insert(key, package)
                .map_err(|error| ShaderLibraryBuildError::Build(error.to_string()))?;
        }
        outputs.insert(
            asset_id,
            CompiledAssetOutput::Ready {
                bytes: shader_bytes,
                dependencies: Vec::new(),
                input_sha256,
            },
        );
        self.active_interface_digests.insert(asset_id, interface_digest);
        self.states.insert(
            asset_id,
            ShaderCompileState::Ready {
                program_digest: program.digest,
                interface_digest,
                source: Box::new(program.source),
            },
        );
        Ok(())
    }
}

enum ProgramLookup {
    BuildOnly,
    Runtime {
        interface_digest: [u8; 32],
        shader_bytes: Vec<u8>,
        /// The single-backend packages of each variant.
        packages: Vec<Vec<(ShaderBackend, ShaderArtifactPackage)>>,
    },
    NeedsCompile {
        cached: Vec<CachedVariant>,
    },
}

/// Look every variant of `program` up. The asset and interface digest of a
/// runtime hit are the plain variant's.
fn lookup_cached_program(
    cache_dir: &Path,
    program: &ShaderProgram,
    sorted_backends: &[ShaderBackend],
    metal_fingerprint: Option<[u8; 32]>,
) -> ProgramLookup {
    let mut build_only = 0usize;
    let mut plain = None;
    let mut cached = Vec::with_capacity(program.variants.len());
    for key in &program.variants {
        cached.push(
            match lookup_cached_shader_backends(cache_dir, key, program.digest, sorted_backends, metal_fingerprint) {
                CacheLookup::AllBuildOnly => {
                    build_only += 1;
                    CachedVariant {
                        packages: Vec::new(),
                        missed_backends: sorted_backends.to_vec(),
                    }
                }
                CacheLookup::AllRuntime {
                    interface_digest,
                    shader_bytes,
                    packages,
                } => {
                    plain.get_or_insert((interface_digest, shader_bytes));
                    CachedVariant {
                        packages,
                        missed_backends: Vec::new(),
                    }
                }
                CacheLookup::NeedsCompile {
                    cached_packages,
                    missed_backends,
                } => CachedVariant {
                    packages: cached_packages,
                    missed_backends,
                },
            },
        );
    }
    if build_only == program.variants.len() {
        return ProgramLookup::BuildOnly;
    }
    match plain {
        Some((interface_digest, shader_bytes)) if cached.iter().all(|variant| variant.missed_backends.is_empty()) => {
            ProgramLookup::Runtime {
                interface_digest,
                shader_bytes,
                packages: cached.into_iter().map(|variant| variant.packages).collect(),
            }
        }
        _ => ProgramLookup::NeedsCompile { cached },
    }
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
    program_digest: [u8; 32],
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
        let key = shader_unit_key(variant_key, program_digest, backend, metal_fingerprint);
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
    context: &CompileContext<'_>,
) -> Result<Vec<DirtyTaskOutcome>, ShaderLibraryBuildError> {
    let available = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let shader_workers = tasks.len().clamp(1, available);
    let variant_workers = available / shader_workers;
    run_in_parallel(shader_workers, tasks.len(), |index| {
        compile_dirty_shader_task(&tasks[index], context, variant_workers)
    })
    .into_iter()
    .collect()
}

/// Call `work` with every index below `count` on up to `workers` threads, and
/// return the results in index order.
fn run_in_parallel<T: Send>(workers: usize, count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let workers = workers.min(count);
    if workers <= 1 {
        return (0..count).map(work).collect();
    }
    let slots: Vec<Mutex<Option<T>>> = (0..count).map(|_| Mutex::new(None)).collect();
    let next_index = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next_index.fetch_add(1, Ordering::Relaxed);
                    let Some(slot) = slots.get(index) else {
                        break;
                    };
                    let result = work(index);
                    *slot.lock().expect("shader worker slot poisoned") = Some(result);
                }
            });
        }
    });
    slots
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .expect("shader worker slot poisoned")
                .expect("every index must produce a result")
        })
        .collect()
}

/// Compile the backends the cache misses for every variant of one shader.
///
/// Every variant is prepared and checked against the others first, so that no
/// unit of a program with an invalid variant reaches the cache.
fn compile_dirty_shader_task(
    task: &DirtyShaderTask,
    context: &CompileContext<'_>,
    workers: usize,
) -> Result<DirtyTaskOutcome, ShaderLibraryBuildError> {
    let CompileContext {
        cache_dir,
        metal_fingerprint,
        deadline,
        should_cancel,
        ..
    } = *context;
    acacia_process_supervisor::check_cancellation("compile project shader", deadline, should_cancel)?;

    let program = &task.program;
    let variants = run_in_parallel(workers, program.variants.len(), |index| {
        prepare_program_variant(&program.source, &program.variants[index], context.imports)
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>();
    let variants = match variants {
        Ok(variants) => variants,
        Err(message) => return Ok(DirtyTaskOutcome::Failed { message }),
    };
    if let Err(error) =
        validate_surface_material_layout(&program.source, variants.iter().map(|variant| &variant.prepared))
    {
        return Ok(DirtyTaskOutcome::Failed {
            message: error.to_string(),
        });
    }

    let missed: Vec<(usize, ShaderBackend)> = task
        .cached
        .iter()
        .enumerate()
        .flat_map(|(index, cached)| cached.missed_backends.iter().map(move |&backend| (index, backend)))
        .collect();
    let save_unit = |index: usize, backend: ShaderBackend, unit: &CachedShaderUnit| {
        let key = &program.variants[index];
        let unit_key = shader_unit_key(key, program.digest, backend, metal_fingerprint);
        save_shader_unit(cache_dir, unit_key, key, unit).map_err(ShaderLibraryBuildError::Build)
    };

    let Some(assets) = variants
        .iter()
        .map(|variant| variant.asset.as_ref())
        .collect::<Option<Vec<_>>>()
    else {
        for (index, backend) in missed {
            let unit = CachedShaderUnit::BuildOnly {
                interface_digest: variants[index].prepared.interface_digest,
            };
            save_unit(index, backend, &unit)?;
        }
        return Ok(DirtyTaskOutcome::BuildOnly);
    };

    if !context.allow_compute
        && assets
            .iter()
            .any(|asset| acacia_shader::engine::shader_compute(asset).is_some())
    {
        return Ok(DirtyTaskOutcome::Failed {
            message: compute_disallowed_message(&program.source.library_key, &program.source.virtual_path),
        });
    }

    let mut shader_bytes = assets
        .iter()
        .map(|asset| acacia_shader::engine::encode_shader(asset))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| ShaderLibraryBuildError::Build(error.to_string()))?;

    let compiled = run_in_parallel(workers, missed.len(), |job| {
        let (index, backend) = missed[job];
        acacia_process_supervisor::check_cancellation("compile project shader backend", deadline, should_cancel)?;
        let prepared = &variants[index].prepared;
        let package = match compile_prepared_variant(prepared, &[backend], deadline, should_cancel) {
            Ok(package) => package,
            Err(ShaderLibraryBuildError::Build(message))
                if cfg!(target_os = "macos") || backend != ShaderBackend::Metal =>
            {
                return Ok(Err(format!(
                    "shader '{}' ({}): {message}",
                    program.source.virtual_path,
                    backend.name()
                )));
            }
            Err(error) => return Err(error),
        };
        let unit = CachedShaderUnit::Runtime {
            interface_digest: prepared.interface_digest,
            shader_bytes: shader_bytes[index].clone(),
            package: package.clone(),
        };
        save_unit(index, backend, &unit)?;
        Ok(Ok(package))
    })
    .into_iter()
    .collect::<Result<Result<Vec<_>, String>, ShaderLibraryBuildError>>()?;
    let compiled = match compiled {
        Ok(compiled) => compiled,
        Err(message) => return Ok(DirtyTaskOutcome::Failed { message }),
    };

    let compiled_backends = compiled.len();
    let mut packages: Vec<_> = task.cached.iter().map(|cached| cached.packages.clone()).collect();
    let cached_backends = packages.iter().map(Vec::len).sum();
    for ((index, backend), package) in missed.into_iter().zip(compiled) {
        packages[index].push((backend, package));
    }
    Ok(DirtyTaskOutcome::Ready {
        interface_digest: variants[0].prepared.interface_digest,
        shader_bytes: shader_bytes.swap_remove(0),
        packages: combine_program_packages(program, &packages)?,
        compiled_backends,
        cached_backends,
    })
}

fn prepare_program_variant(
    source: &ProjectShaderSource,
    key: &VariantKey,
    imports: &BTreeMap<String, String>,
) -> Result<PreparedProgramVariant, String> {
    let composed = compose_project_shader_variant(source, imports, &key.defines).map_err(|error| error.to_string())?;
    let path = &source.virtual_path;
    let prepared = prepare_variant(composed).map_err(|error| format!("shader '{path}': {error}"))?;
    let asset = shader_asset_for_variant(&prepared).map_err(|error| format!("shader '{path}': {error}"))?;
    Ok(PreparedProgramVariant { prepared, asset })
}

/// Join the single-backend packages of each variant of `program`.
fn combine_program_packages(
    program: &ShaderProgram,
    packages: &[Vec<(ShaderBackend, ShaderArtifactPackage)>],
) -> Result<Vec<(VariantKey, ShaderArtifactPackage)>, ShaderLibraryBuildError> {
    program
        .variants
        .iter()
        .zip(packages)
        .map(|(key, packages)| {
            let combined = combine_single_backend_packages(key, packages).map_err(ShaderLibraryBuildError::Build)?;
            Ok((key.clone(), combined))
        })
        .collect()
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
    define_sets: DefineSets,
    message: String,
    input_sha256: [u8; 32],
    request: &ProjectMaterialCompileRequest<'_>,
    sorted_backends: &[ShaderBackend],
    outputs: &mut HashMap<AssetId, CompiledAssetOutput>,
    failures: &mut Vec<AssetFailure>,
    stage: &mut CompiledShadersStage,
) -> Result<(), ShaderLibraryBuildError> {
    let keep_last_good = if request.isolate_failures {
        restore_compatible_shader_last_good(
            asset_id,
            define_sets,
            request.previous,
            sorted_backends,
            request.allow_compute,
            stage,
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
    stage.states.insert(
        asset_id,
        ShaderCompileState::Failed {
            virtual_path: virtual_path.to_string(),
            input_sha256,
        },
    );
    Ok(())
}

/// Put the previous library's packages of a failed shader back, if they are
/// exactly the variants of `define_sets` on every requested backend.
fn restore_compatible_shader_last_good(
    asset_id: AssetId,
    define_sets: DefineSets,
    previous: &PreviousProjectMaterialState,
    sorted_backends: &[ShaderBackend],
    allow_compute: bool,
    stage: &mut CompiledShadersStage,
) -> Result<bool, ShaderLibraryBuildError> {
    let Some(prev) = previous.shaders.get(&asset_id) else {
        return Ok(false);
    };
    if prev.interface_digest == [0; 32] || define_sets.is_empty() || prev.packages.len() != define_sets.len() {
        return Ok(false);
    }
    let Ok(decoded_shader) = acacia_shader::engine::decode_shader(&prev.shader_bytes) else {
        return Ok(false);
    };
    let plain_key = shader_variant_key(asset_id);
    if acacia_shader::engine::shader_key(&decoded_shader) != &plain_key {
        return Ok(false);
    }
    if !allow_compute && acacia_shader::engine::shader_compute(&decoded_shader).is_some() {
        return Ok(false);
    }
    let mut selected = Vec::with_capacity(define_sets.len());
    for defines in define_sets {
        let key = VariantKey::new(plain_key.shader.clone(), owned_defines(defines));
        let Some(package) = prev
            .packages
            .get(&key)
            .and_then(|package| select_package_backends(&key, package, sorted_backends))
        else {
            return Ok(false);
        };
        selected.push((key, package));
    }
    for (key, package) in selected {
        stage
            .shader_library
            .insert(key, package)
            .map_err(|error| ShaderLibraryBuildError::Build(error.to_string()))?;
    }
    stage.active_interface_digests.insert(asset_id, prev.interface_digest);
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
    program_digest: [u8; 32],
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
    sha256_hash_field(&mut hasher, &program_digest);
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
