//! Importers a C# assembly declares with `[AssetImporter]`, run inside the
//! import worker through the .NET runtime the editor hosts.
//!
//! The worker reads each declared assembly once, checks the bytes against the
//! digest the coordinator sent and loads exactly those bytes, so the digest
//! recorded in every import action names the code that produced it.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_asset::{
    AssetKey, AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportAssetDependency, ImportExecuteRequest,
    ImportProgressSink, ImportProgressUpdate, ImportResult, Importer, ImporterMetadata, ImporterSettingField,
    ImporterSettingType, ImporterSettingsSchema, Sha256Digest, hash_bytes,
};
use acacia_import_protocol::ManagedImporterRuntime;
use acacia_script_cs::hosting::abi::ManagedHostKind;
use acacia_script_cs::hosting::bridge::CoreClrHost;
use acacia_script_cs::hosting::runtime::ScriptingError;
use serde::{Deserialize, Serialize};

const BOOTSTRAP_TYPE: &str = "Acacia.Editor.Assets.AssetImportWorkerBootstrap, Acacia.Editor";
const MAX_ERROR_BYTES: i32 = 16 * 1024 * 1024;

type LoadAssemblyFn = unsafe extern "C" fn(*const u8, i32, *const u8, i32, *mut *mut u8, *mut i32) -> i32;
type AnalyzeFn = unsafe extern "C" fn(i32, *const u8, i32, *mut *mut u8, *mut i32) -> i32;
type ImportFn = unsafe extern "C" fn(i32, *const u8, i32, *mut *mut u8, *mut i32) -> i32;
type WorkerCallbackFn = unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32;
type SetWorkerCallbackFn = unsafe extern "C" fn(WorkerCallbackFn);
type CancelFn = extern "C" fn();
type FreeResultFn = extern "C" fn();
type ReadErrorFn = unsafe extern "C" fn(*mut u8, i32) -> i32;

thread_local! {
    static ACTIVE_EXECUTE_CTX: Cell<*const ImportExecuteRequest> = const { Cell::new(std::ptr::null()) };
    static ACTIVE_PROGRESS_SINK: Cell<Option<*mut dyn ImportProgressSink>> = const { Cell::new(None) };
    static LAST_DEPENDENCY_BYTES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static LAST_DEPENDENCY_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

struct ActiveExecuteGuard;

impl ActiveExecuteGuard {
    fn enter(ctx: &ImportExecuteRequest, progress: &mut dyn ImportProgressSink) -> Self {
        ACTIVE_EXECUTE_CTX.set(std::ptr::from_ref(ctx));
        // SAFETY: `ActiveExecuteGuard` is stack-scoped inside `ManagedImporter::execute`
        // and clears the pointer on `Drop` before `progress` can end its borrow.
        let sink_ptr: *mut dyn ImportProgressSink = unsafe {
            std::mem::transmute::<*mut (dyn ImportProgressSink + '_), *mut (dyn ImportProgressSink + 'static)>(
                std::ptr::from_mut(progress),
            )
        };
        ACTIVE_PROGRESS_SINK.set(Some(sink_ptr));
        LAST_DEPENDENCY_BYTES.with(|slot| slot.borrow_mut().clear());
        LAST_DEPENDENCY_ERROR.with(|slot| slot.borrow_mut().clear());
        Self
    }
}

impl Drop for ActiveExecuteGuard {
    fn drop(&mut self) {
        ACTIVE_EXECUTE_CTX.set(std::ptr::null());
        ACTIVE_PROGRESS_SINK.set(None);
        LAST_DEPENDENCY_BYTES.with(|slot| slot.borrow_mut().clear());
        LAST_DEPENDENCY_ERROR.with(|slot| slot.borrow_mut().clear());
    }
}

/// One importer a managed assembly declared, with that assembly's digest.
pub(crate) struct LoadedManagedImporter {
    pub(crate) assembly_path: PathBuf,
    pub(crate) assembly_sha256: Sha256Digest,
    pub(crate) importer: ManagedImporter,
}

/// Every loaded managed importer together with the cancel hook invoked from the
/// worker's coordinator-input thread when a `Cancel` frame arrives.
pub(crate) struct LoadedManagedImporters {
    pub(crate) importers: Vec<LoadedManagedImporter>,
    pub(crate) cancel_hook: Arc<dyn Fn() + Send + Sync>,
}

/// Starts the .NET runtime and loads every importer the runtime's assemblies
/// declare, in assembly order.
pub(crate) fn load_managed_importers(
    runtime: &ManagedImporterRuntime,
) -> Result<LoadedManagedImporters, ManagedImporterLoadError> {
    let bootstrap = Arc::new(Bootstrap::start(runtime)?);
    let mut loaded = Vec::new();
    for assembly in runtime.assemblies() {
        let path = PathBuf::from(assembly.assembly_path());
        let read_error = |source| ManagedImporterLoadError::ReadAssembly {
            path: path.clone(),
            source,
        };
        if path.canonicalize().map_err(read_error)? != path {
            return Err(ManagedImporterLoadError::NonCanonicalAssemblyPath { path: path.clone() });
        }
        let image = std::fs::read(&path).map_err(read_error)?;
        let actual = hash_bytes(&image);
        if &actual != assembly.sha256() {
            return Err(ManagedImporterLoadError::AssemblyDigest {
                path,
                expected: assembly.sha256().clone(),
                actual,
            });
        }
        let declarations =
            bootstrap
                .load_assembly(&path, &image)
                .map_err(|detail| ManagedImporterLoadError::LoadAssembly {
                    path: path.clone(),
                    detail,
                })?;
        for (declaration, settings_schema) in declarations {
            loaded.push(LoadedManagedImporter {
                assembly_path: path.clone(),
                assembly_sha256: actual.clone(),
                importer: ManagedImporter {
                    handle: declaration.handle,
                    metadata: ImporterMetadata::new(
                        declaration.id,
                        declaration.algorithm_version,
                        declaration.package,
                        declaration.extensions,
                    ),
                    settings_schema,
                    bootstrap: Arc::clone(&bootstrap),
                },
            });
        }
    }
    let cancel_bootstrap = Arc::clone(&bootstrap);
    let cancel_hook: Arc<dyn Fn() + Send + Sync> = Arc::new(move || cancel_bootstrap.cancel());
    Ok(LoadedManagedImporters {
        importers: loaded,
        cancel_hook,
    })
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ManagedImporterLoadError {
    #[error("failed to start the .NET runtime for managed importers: {0}")]
    Host(#[source] ScriptingError),
    #[error("managed importer assembly path `{path}` is not its canonical path")]
    NonCanonicalAssemblyPath { path: PathBuf },
    #[error("failed to read managed importer assembly `{path}`: {source}")]
    ReadAssembly { path: PathBuf, source: std::io::Error },
    #[error("managed importer assembly `{path}` has digest {actual}, not the declared {expected}")]
    AssemblyDigest {
        path: PathBuf,
        expected: Sha256Digest,
        actual: Sha256Digest,
    },
    #[error("failed to load managed importer assembly `{path}`: {detail}")]
    LoadAssembly { path: PathBuf, detail: String },
}

/// An `[AssetImporter]` class, called through its bootstrap handle.
pub(crate) struct ManagedImporter {
    handle: i32,
    metadata: ImporterMetadata,
    settings_schema: ImporterSettingsSchema,
    bootstrap: Arc<Bootstrap>,
}

impl Importer for ManagedImporter {
    fn metadata(&self) -> ImporterMetadata {
        self.metadata.clone()
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        self.settings_schema.clone()
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let failed = |detail: String| {
            AssetRegistryError::Import(format!(
                "managed importer `{}` analyze failed: {detail}",
                self.metadata.id
            ))
        };
        let settings_aval = acacia_binary::binary_value::encode_table(request.settings().values())
            .map_err(|error| failed(format!("failed to encode importer settings: {error}")))?;
        let raw = self
            .bootstrap
            .analyze(
                self.handle,
                request.source_path(),
                request.source_key().path_without_scheme(),
                &settings_aval,
            )
            .map_err(failed)?;

        let mut seen_inputs = HashSet::new();
        let mut source_inputs = Vec::with_capacity(raw.source_inputs.len());
        for input in raw.source_inputs {
            let resolved = resolve_managed_source_input(request.source_path(), &input).map_err(failed)?;
            if seen_inputs.insert(resolved.clone()) {
                source_inputs.push(resolved);
            }
        }

        let mut canonical_deps = Vec::with_capacity(raw.dependencies.len());
        for dep in raw.dependencies {
            let canonical = canonicalize_managed_asset_reference(&dep).map_err(failed)?;
            if request.resolve_asset_reference(&canonical).is_none() {
                return Err(failed(format!("declared unknown asset dependency `{dep}`")));
            }
            canonical_deps.push(canonical);
        }

        Ok(ImportAnalysis::new(self.metadata.algorithm_version.clone())?
            .with_source_inputs(source_inputs)?
            .with_resolved_asset_references(request, canonical_deps)?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let failed = |detail: String| {
            AssetRegistryError::Import(format!("managed importer `{}` failed: {detail}", self.metadata.id))
        };
        if progress.is_cancelled() {
            return Err(failed("import was cancelled".to_string()));
        }
        let settings_aval = acacia_binary::binary_value::encode_table(ctx.settings().values())
            .map_err(|error| failed(format!("failed to encode importer settings: {error}")))?;
        let source_inputs = execute_source_input_paths(ctx).map_err(failed)?;
        let result = {
            let _guard = ActiveExecuteGuard::enter(ctx, progress);
            self.bootstrap
                .import(
                    self.handle,
                    ctx.source_path(),
                    ctx.source_key().path_without_scheme(),
                    &source_inputs,
                    &settings_aval,
                )
                .map_err(failed)?
        };
        let dependencies: Vec<_> = ctx
            .asset_dependencies()
            .iter()
            .map(ImportAssetDependency::asset_id)
            .collect();
        let mut outputs = Vec::new();
        for (output, data) in decode_outputs(&result).map_err(failed)? {
            let (asset_id, subasset) = match output.name {
                None => (ctx.asset_id(), None),
                Some(name) => (ctx.subasset_id(&name)?, Some(name)),
            };
            let written = match output.kind {
                ImportOutputKind::Text => acacia_import_core::typed::write_output(
                    ctx,
                    asset_id,
                    subasset,
                    <acacia_loader::Text as acacia_core::Asset>::TYPE_NAME,
                    data,
                    dependencies.clone(),
                )?,
                ImportOutputKind::Bytes => acacia_import_core::typed::write_output(
                    ctx,
                    asset_id,
                    subasset,
                    <acacia_loader::Bytes as acacia_core::Asset>::TYPE_NAME,
                    data,
                    dependencies.clone(),
                )?,
                ImportOutputKind::Data => {
                    let type_name = output
                        .type_name
                        .ok_or_else(|| failed("data output is missing its type name".to_string()))?;
                    let value = acacia_binary::binary_value::decode(data)
                        .map_err(|error| failed(format!("data output `{type_name}` is not valid AVAL: {error}")))?;
                    let valid_header = match &value {
                        acacia_binary::Value::Table(table) => {
                            table.get("type").and_then(acacia_binary::Value::as_str) == Some(type_name.as_str())
                        }
                        _ => false,
                    };
                    if !valid_header {
                        return Err(failed(format!(
                            "data output `{type_name}` root table must declare matching `type` header"
                        )));
                    }
                    acacia_import_core::typed::write_typed_acaciadata_output(
                        ctx,
                        asset_id,
                        subasset,
                        type_name,
                        value,
                        dependencies.clone(),
                    )?
                }
            };
            outputs.push(written);
        }
        Ok(ImportResult { outputs })
    }
}

/// The managed bootstrap's entry points. The managed side keeps one result
/// buffer and one error at a time, so every call holds `gate` until it has
/// copied what it needs.
struct Bootstrap {
    load_assembly: LoadAssemblyFn,
    analyze: AnalyzeFn,
    import: ImportFn,
    cancel: CancelFn,
    free_result: FreeResultFn,
    read_error: ReadErrorFn,
    gate: Mutex<()>,
    // Keeps the entry points valid; dropped last.
    _host: CoreClrHost,
}

impl Bootstrap {
    fn start(runtime: &ManagedImporterRuntime) -> Result<Self, ManagedImporterLoadError> {
        let dir = Path::new(runtime.editor_assembly_dir());
        let editor_dll = dir.join("Acacia.Editor.dll");
        let host = CoreClrHost::init_with_hostfxr(
            &dir.join("Acacia.Editor.runtimeconfig.json"),
            Path::new(runtime.hostfxr_path()),
            ManagedHostKind::Editor,
        )
        .map_err(ManagedImporterLoadError::Host)?;
        let clr = host.runtime();
        // SAFETY: each field names an `[UnmanagedCallersOnly]` method of
        // `AssetImportWorkerBootstrap` whose native signature is the field's
        // type. The pointers stay valid while `_host`, dropped last, lives.
        unsafe {
            let set_read_dependency: SetWorkerCallbackFn = clr
                .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "SetReadDependencyCallback")
                .map_err(ManagedImporterLoadError::Host)?;
            set_read_dependency(read_dependency_native_callback);
            let set_report_progress: SetWorkerCallbackFn = clr
                .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "SetReportProgressCallback")
                .map_err(ManagedImporterLoadError::Host)?;
            set_report_progress(report_progress_native_callback);
            let set_is_cancelled: SetWorkerCallbackFn = clr
                .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "SetIsCancelledCallback")
                .map_err(ManagedImporterLoadError::Host)?;
            set_is_cancelled(is_cancelled_native_callback);
            Ok(Self {
                load_assembly: clr
                    .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "LoadAssembly")
                    .map_err(ManagedImporterLoadError::Host)?,
                analyze: clr
                    .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "Analyze")
                    .map_err(ManagedImporterLoadError::Host)?,
                import: clr
                    .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "Import")
                    .map_err(ManagedImporterLoadError::Host)?,
                cancel: clr
                    .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "Cancel")
                    .map_err(ManagedImporterLoadError::Host)?,
                free_result: clr
                    .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "FreeResult")
                    .map_err(ManagedImporterLoadError::Host)?,
                read_error: clr
                    .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "ReadError")
                    .map_err(ManagedImporterLoadError::Host)?,
                gate: Mutex::new(()),
                _host: host,
            })
        }
    }

    fn cancel(&self) {
        (self.cancel)();
    }

    fn load_assembly(
        &self,
        path: &Path,
        image: &[u8],
    ) -> Result<Vec<(ManagedImporterDeclaration, ImporterSettingsSchema)>, String> {
        let path = path.to_string_lossy();
        let path_len = buffer_len(path.as_bytes())?;
        let image_len = buffer_len(image)?;
        let framed = self.call(|result, result_len| {
            // SAFETY: both buffers outlive the call; the managed side copies them.
            unsafe { (self.load_assembly)(path.as_ptr(), path_len, image.as_ptr(), image_len, result, result_len) }
        })?;
        decode_declarations(&framed)
    }

    fn analyze(
        &self,
        handle: i32,
        source_path: &str,
        asset_path: &str,
        settings_aval: &[u8],
    ) -> Result<ManagedAnalysisResult, String> {
        let request = encode_framed_request(
            &ManagedAnalyzeRequest {
                source_path,
                asset_path,
            },
            settings_aval,
        )?;
        let request_len = buffer_len(&request)?;
        let json = self.call(|result, result_len| {
            // SAFETY: the request buffer outlives the call; the managed side reads it synchronously.
            unsafe { (self.analyze)(handle, request.as_ptr(), request_len, result, result_len) }
        })?;
        serde_json::from_slice(&json).map_err(|error| format!("managed analysis result is malformed: {error}"))
    }

    fn import(
        &self,
        handle: i32,
        source_path: &str,
        asset_path: &str,
        source_inputs: &[String],
        settings_aval: &[u8],
    ) -> Result<Vec<u8>, String> {
        let request = encode_framed_request(
            &ManagedImportRequest {
                source_path,
                asset_path,
                source_inputs,
            },
            settings_aval,
        )?;
        let request_len = buffer_len(&request)?;
        self.call(|result, result_len| {
            // SAFETY: the request buffer outlives the call; the managed side reads it synchronously.
            unsafe { (self.import)(handle, request.as_ptr(), request_len, result, result_len) }
        })
    }

    fn call(&self, invoke: impl FnOnce(*mut *mut u8, *mut i32) -> i32) -> Result<Vec<u8>, String> {
        let _gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        let mut result: *mut u8 = std::ptr::null_mut();
        let mut result_len: i32 = 0;
        let code = invoke(&mut result, &mut result_len);
        let copied = if code != 0 {
            Err(self.read_error(code))
        } else if result.is_null() || result_len < 0 {
            Err("the managed bootstrap returned an invalid buffer".to_string())
        } else {
            // SAFETY: the managed side pinned `result_len` bytes at `result`
            // and keeps them until `free_result` below.
            Ok(unsafe { std::slice::from_raw_parts(result, result_len as usize) }.to_vec())
        };
        (self.free_result)();
        copied
    }

    fn read_error(&self, code: i32) -> String {
        // SAFETY: a null buffer with zero capacity asks for the length only.
        let size = unsafe { (self.read_error)(std::ptr::null_mut(), 0) };
        if !(1..=MAX_ERROR_BYTES).contains(&size) {
            return format!("the managed bootstrap failed with code {code} and no message");
        }
        let mut bytes = vec![0; size as usize];
        // SAFETY: `bytes` holds exactly `size` writable bytes.
        if unsafe { (self.read_error)(bytes.as_mut_ptr(), size) } != size {
            return format!("the managed bootstrap failed with code {code}; its message changed while it was read");
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

fn buffer_len(bytes: &[u8]) -> Result<i32, String> {
    i32::try_from(bytes.len()).map_err(|_| "a managed importer buffer exceeds 2 GiB".to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ManagedAnalyzeRequest<'a> {
    source_path: &'a str,
    asset_path: &'a str,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ManagedAnalysisResult {
    source_inputs: Vec<String>,
    dependencies: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ManagedImportRequest<'a> {
    source_path: &'a str,
    asset_path: &'a str,
    source_inputs: &'a [String],
}

fn canonicalize_managed_asset_reference(reference: &str) -> Result<String, String> {
    let trimmed = reference.trim();
    if trimmed.is_empty() || trimmed != reference {
        return Err(format!("invalid asset dependency reference `{reference}`"));
    }
    let key = if reference.contains("://") {
        AssetKey::parse(reference)
    } else {
        AssetKey::project(reference)
    }
    .map_err(|error| format!("invalid asset dependency `{reference}`: {error}"))?;
    Ok(key.to_string())
}

fn resolve_managed_source_input(source_path: &str, raw: &str) -> Result<PathBuf, String> {
    if raw.trim().is_empty() {
        return Err("source input path must not be empty".to_string());
    }
    #[cfg(not(windows))]
    if raw.contains('\\') {
        return Err(format!("source input path `{raw}` must use forward slashes"));
    }
    let candidate = Path::new(raw);
    let combined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        let parent = Path::new(source_path)
            .parent()
            .ok_or_else(|| format!("source path `{source_path}` has no parent directory"))?;
        parent.join(candidate)
    };
    normalize_lexical_path(&combined, raw)
}

fn normalize_lexical_path(path: &Path, raw: &str) -> Result<PathBuf, String> {
    let mut normalized = PathBuf::new();
    let mut normal_depth = 0usize;
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if normal_depth == 0 {
                    return Err(format!("source input path `{raw}` escapes the filesystem root"));
                }
                normalized.pop();
                normal_depth -= 1;
            }
            Component::Normal(part) => {
                normalized.push(part);
                normal_depth += 1;
            }
        }
    }
    if !normalized.is_absolute() {
        return Err(format!("source input path `{raw}` did not resolve to an absolute path"));
    }
    Ok(normalized)
}

fn execute_source_input_paths(ctx: &ImportExecuteRequest) -> Result<Vec<String>, String> {
    let asset_root = Path::new(ctx.asset_root());
    let mut paths = Vec::with_capacity(ctx.source_inputs().len());
    for input in ctx.source_inputs() {
        let without_scheme = input.source_key().path_without_scheme();
        let relative = without_scheme
            .strip_prefix("assets/")
            .ok_or_else(|| format!("source input `{}` is not under `assets/`", input.source_key()))?;
        paths.push(asset_root.join(relative).to_string_lossy().into_owned());
    }
    Ok(paths)
}

unsafe extern "C" fn read_dependency_native_callback(
    ref_ptr: *const u8,
    ref_len: i32,
    out_ptr: *mut u8,
    out_cap: i32,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        read_dependency_native_inner(ref_ptr, ref_len, out_ptr, out_cap)
    }))
    .unwrap_or_else(|_| {
        set_last_dependency_error("panic while reading managed asset dependency".to_string());
        -1
    })
}

fn set_last_dependency_error(message: String) {
    LAST_DEPENDENCY_ERROR.with(|slot| *slot.borrow_mut() = message);
}

fn read_dependency_native_inner(ref_ptr: *const u8, ref_len: i32, out_ptr: *mut u8, out_cap: i32) -> i32 {
    if ref_ptr.is_null() && ref_len == -1 {
        return LAST_DEPENDENCY_ERROR.with(|slot| {
            let mut message = slot.borrow_mut();
            let bytes = message.as_bytes();
            let Ok(len) = i32::try_from(bytes.len()) else {
                return -1;
            };
            if out_ptr.is_null() && out_cap == 0 {
                return len;
            }
            if out_ptr.is_null() || out_cap < len {
                return -1;
            }
            // SAFETY: caller provides `out_cap >= len` writable bytes at `out_ptr`.
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, bytes.len());
            }
            message.clear();
            len
        });
    }

    if ref_ptr.is_null() && ref_len == 0 {
        return LAST_DEPENDENCY_BYTES.with(|slot| {
            let mut bytes = slot.borrow_mut();
            let Ok(len) = i32::try_from(bytes.len()) else {
                return -1;
            };
            if out_ptr.is_null() || out_cap < len {
                return -1;
            }
            if !bytes.is_empty() {
                // SAFETY: caller provides `out_cap >= len` writable bytes at `out_ptr`.
                unsafe {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, bytes.len());
                }
            }
            bytes.clear();
            len
        });
    }

    if ref_ptr.is_null() || ref_len <= 0 || ref_len > MAX_ERROR_BYTES || !out_ptr.is_null() || out_cap != 0 {
        set_last_dependency_error("invalid ReadDependency callback arguments".to_string());
        return -1;
    }

    // SAFETY: caller guarantees `ref_ptr` holds `ref_len` readable UTF-8 bytes for this call.
    let ref_bytes = unsafe { std::slice::from_raw_parts(ref_ptr, ref_len as usize) };
    let Ok(raw_ref) = std::str::from_utf8(ref_bytes) else {
        set_last_dependency_error("asset dependency path is not valid UTF-8".to_string());
        return -1;
    };

    let ctx_ptr = ACTIVE_EXECUTE_CTX.get();
    if ctx_ptr.is_null() {
        set_last_dependency_error("ReadDependency can only be called while Import is running".to_string());
        return -1;
    }
    // SAFETY: `ActiveExecuteGuard` on this thread's call stack owns the borrow of `ctx_ptr`.
    let ctx = unsafe { &*ctx_ptr };

    let canonical = match canonicalize_managed_asset_reference(raw_ref) {
        Ok(canonical) => canonical,
        Err(error) => {
            set_last_dependency_error(error);
            return -1;
        }
    };
    let Some(asset_id) = ctx.resolve_asset_reference(&canonical) else {
        set_last_dependency_error(format!("asset dependency `{raw_ref}` was not declared by Analyze"));
        return -1;
    };
    let bytes = match ctx.read_asset_dependency(asset_id) {
        Ok(bytes) => bytes,
        Err(error) => {
            set_last_dependency_error(error.to_string());
            return -1;
        }
    };
    let Ok(len) = i32::try_from(bytes.len()) else {
        set_last_dependency_error(format!("asset dependency `{raw_ref}` exceeds 2 GiB"));
        return -1;
    };
    LAST_DEPENDENCY_BYTES.with(|slot| *slot.borrow_mut() = bytes);
    len
}

unsafe extern "C" fn is_cancelled_native_callback(_: *const u8, _: i32, _: *mut u8, _: i32) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ACTIVE_PROGRESS_SINK.get().map_or(0, |sink_ptr| {
            // SAFETY: `ActiveExecuteGuard` on this thread's call stack owns the borrow of `sink_ptr`.
            let sink = unsafe { &*sink_ptr };
            i32::from(sink.is_cancelled())
        })
    }))
    .unwrap_or(0)
}

unsafe extern "C" fn report_progress_native_callback(
    payload_ptr: *const u8,
    payload_len: i32,
    err_ptr: *mut u8,
    err_cap: i32,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        report_progress_native_inner(payload_ptr, payload_len, err_ptr, err_cap)
    }))
    .unwrap_or(-1)
}

fn write_callback_error(message: &str, err_ptr: *mut u8, err_cap: i32) -> i32 {
    if err_ptr.is_null() || err_cap <= 0 {
        return -1;
    }
    let bytes = message.as_bytes();
    let count = bytes.len().min(err_cap as usize);
    // SAFETY: caller guarantees `err_ptr` holds `err_cap >= count` writable bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), err_ptr, count);
    }
    count as i32
}

fn report_progress_native_inner(payload_ptr: *const u8, payload_len: i32, err_ptr: *mut u8, err_cap: i32) -> i32 {
    if payload_ptr.is_null() || !(17..=MAX_ERROR_BYTES).contains(&payload_len) {
        return write_callback_error("invalid ReportProgress payload", err_ptr, err_cap);
    }
    // SAFETY: caller guarantees `payload_ptr` holds `payload_len` readable bytes for this call.
    let payload = unsafe { std::slice::from_raw_parts(payload_ptr, payload_len as usize) };
    let completed_raw = i64::from_le_bytes(payload[0..8].try_into().expect("8 bytes"));
    let has_total_raw = payload[8];
    let total_raw = i64::from_le_bytes(payload[9..17].try_into().expect("8 bytes"));
    let Ok(stage) = std::str::from_utf8(&payload[17..]) else {
        return write_callback_error("import progress stage is not valid UTF-8", err_ptr, err_cap);
    };

    let Ok(completed) = u64::try_from(completed_raw) else {
        return write_callback_error("import progress completed count must not be negative", err_ptr, err_cap);
    };
    let total = match has_total_raw {
        0 => None,
        1 => match u64::try_from(total_raw) {
            Ok(value) => Some(value),
            Err(_) => {
                return write_callback_error("import progress total count must not be negative", err_ptr, err_cap);
            }
        },
        _ => return write_callback_error("invalid ReportProgress total flag", err_ptr, err_cap),
    };

    let update = match ImportProgressUpdate::new(stage, completed, total) {
        Ok(update) => update,
        Err(error) => return write_callback_error(&error.to_string(), err_ptr, err_cap),
    };

    let Some(sink_ptr) = ACTIVE_PROGRESS_SINK.get() else {
        return write_callback_error(
            "ReportProgress can only be called while Import is running",
            err_ptr,
            err_cap,
        );
    };
    // SAFETY: `ActiveExecuteGuard` on this thread's call stack owns the mutable borrow of `sink_ptr`.
    let sink = unsafe { &mut *sink_ptr };
    sink.report(update);
    0
}

fn encode_framed_request<H: Serialize>(header: &H, payload: &[u8]) -> Result<Vec<u8>, String> {
    let header_bytes =
        serde_json::to_vec(header).map_err(|error| format!("failed to encode managed request header: {error}"))?;
    let header_len =
        u32::try_from(header_bytes.len()).map_err(|_| "managed request header exceeds 4 GiB".to_string())?;
    let mut framed = Vec::with_capacity(4 + header_bytes.len() + payload.len());
    framed.extend_from_slice(&header_len.to_le_bytes());
    framed.extend_from_slice(&header_bytes);
    framed.extend_from_slice(payload);
    Ok(framed)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ManagedImporterDeclaration {
    handle: i32,
    id: String,
    algorithm_version: String,
    package: String,
    extensions: Vec<String>,
    #[serde(default)]
    settings_schema: Option<ManagedSettingsSchema>,
    #[serde(default)]
    default_settings_length: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManagedSettingsSchema {
    fields: Vec<ManagedSettingField>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManagedSettingField {
    key: String,
    #[serde(rename = "type")]
    setting_type: ImporterSettingType,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    tooltip: Option<String>,
    #[serde(default)]
    hidden: bool,
}

fn decode_declarations(framed: &[u8]) -> Result<Vec<(ManagedImporterDeclaration, ImporterSettingsSchema)>, String> {
    let malformed = |reason: &str| format!("managed importer declarations are malformed: {reason}");
    let (header_len, rest) = framed
        .split_first_chunk::<4>()
        .ok_or_else(|| malformed("missing header length"))?;
    let (header, mut blobs) = rest
        .split_at_checked(u32::from_le_bytes(*header_len) as usize)
        .ok_or_else(|| malformed("header is truncated"))?;
    let declarations: Vec<ManagedImporterDeclaration> =
        serde_json::from_slice(header).map_err(|error| malformed(&error.to_string()))?;
    let mut result = Vec::with_capacity(declarations.len());
    for declaration in declarations {
        let (defaults_bytes, rest) = blobs
            .split_at_checked(declaration.default_settings_length)
            .ok_or_else(|| malformed("default settings payload is truncated"))?;
        blobs = rest;
        let schema = build_settings_schema(&declaration, defaults_bytes)?;
        result.push((declaration, schema));
    }
    if !blobs.is_empty() {
        return Err(malformed("trailing default settings bytes"));
    }
    Ok(result)
}

fn build_settings_schema(
    declaration: &ManagedImporterDeclaration,
    defaults_bytes: &[u8],
) -> Result<ImporterSettingsSchema, String> {
    let Some(schema_dto) = declaration.settings_schema.as_ref() else {
        if !defaults_bytes.is_empty() {
            return Err(format!(
                "managed importer `{}` has default settings bytes without a settings schema",
                declaration.id
            ));
        }
        return Ok(ImporterSettingsSchema::empty());
    };
    let mut defaults = acacia_binary::binary_value::decode_table(defaults_bytes).map_err(|error| {
        format!(
            "managed importer `{}` defaults are invalid AVAL: {error}",
            declaration.id
        )
    })?;
    let mut fields = Vec::with_capacity(schema_dto.fields.len());
    for spec in &schema_dto.fields {
        let default = defaults.remove(&spec.key).ok_or_else(|| {
            format!(
                "managed importer `{}` default settings are missing field `{}`",
                declaration.id, spec.key
            )
        })?;
        let mut field = ImporterSettingField::new(spec.setting_type.clone(), default).map_err(|error| {
            format!(
                "managed importer `{}` setting `{}` has an invalid schema or default: {error}",
                declaration.id, spec.key
            )
        })?;
        if let Some(label) = &spec.label {
            field = field.with_label(label.clone());
        }
        if let Some(tooltip) = &spec.tooltip {
            field = field.with_tooltip(tooltip.clone());
        }
        if spec.hidden {
            field = field.with_hidden(true);
        }
        fields.push((spec.key.clone(), field));
    }
    if let Some(extra) = defaults.keys().next() {
        return Err(format!(
            "managed importer `{}` default settings contain undeclared field `{extra}`",
            declaration.id
        ));
    }
    ImporterSettingsSchema::new(fields).map_err(|error| {
        format!(
            "managed importer `{}` settings schema is invalid: {error}",
            declaration.id
        )
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportOutputsHeader {
    outputs: Vec<ImportOutputHeader>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportOutputHeader {
    name: Option<String>,
    kind: ImportOutputKind,
    #[serde(default)]
    type_name: Option<String>,
    length: usize,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ImportOutputKind {
    Text,
    Bytes,
    Data,
}

/// Splits the bootstrap's import result: a little-endian header length, the
/// JSON header, then each output's data in header order, main asset first.
fn decode_outputs(result: &[u8]) -> Result<Vec<(ImportOutputHeader, &[u8])>, String> {
    let malformed = |reason: &str| format!("the managed import result is malformed: {reason}");
    let (header_len, rest) = result
        .split_first_chunk::<4>()
        .ok_or_else(|| malformed("it has no header length"))?;
    let (header, mut data) = rest
        .split_at_checked(u32::from_le_bytes(*header_len) as usize)
        .ok_or_else(|| malformed("its header is truncated"))?;
    let header: ImportOutputsHeader = serde_json::from_slice(header).map_err(|error| malformed(&error.to_string()))?;
    let mut outputs = Vec::with_capacity(header.outputs.len());
    for (index, output) in header.outputs.into_iter().enumerate() {
        if (index == 0) != output.name.is_none() {
            return Err(malformed("only its first output may be the main asset"));
        }
        let (payload, rest) = data
            .split_at_checked(output.length)
            .ok_or_else(|| malformed("its data is truncated"))?;
        data = rest;
        outputs.push((output, payload));
    }
    if outputs.is_empty() || !data.is_empty() {
        return Err(malformed("its outputs do not match its data"));
    }
    Ok(outputs)
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/managed_importer/mod.rs"]
mod tests;
