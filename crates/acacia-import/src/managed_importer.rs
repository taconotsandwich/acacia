//! Importers a C# assembly declares with `[AssetImporter]`, run inside the
//! import worker through the .NET runtime the editor hosts.
//!
//! The worker reads each declared assembly once, checks the bytes against the
//! digest the coordinator sent and loads exactly those bytes, so the digest
//! recorded in every import action names the code that produced it.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportOutput,
    ImportProgressSink, ImportResult, ImportStage, Importer, ImporterMetadata,
    ImporterSettingsSchema, Sha256Digest, hash_bytes,
};
use acacia_import_protocol::ManagedImporterRuntime;
use acacia_script_cs::hosting::abi::ManagedHostKind;
use acacia_script_cs::hosting::bridge::CoreClrHost;
use acacia_script_cs::hosting::runtime::ScriptingError;
use serde::Deserialize;

const BOOTSTRAP_TYPE: &str = "Acacia.Editor.Assets.AssetImportWorkerBootstrap, Acacia.Editor";
const MAX_ERROR_BYTES: i32 = 16 * 1024 * 1024;

type LoadAssemblyFn =
    unsafe extern "C" fn(*const u8, i32, *const u8, i32, *mut *mut u8, *mut i32) -> i32;
type ImportFn = unsafe extern "C" fn(i32, *const u8, i32, *mut *mut u8, *mut i32) -> i32;
type FreeResultFn = unsafe extern "C" fn();
type ReadErrorFn = unsafe extern "C" fn(*mut u8, i32) -> i32;

/// One importer a managed assembly declared, with that assembly's digest.
pub(crate) struct LoadedManagedImporter {
    pub(crate) assembly_path: PathBuf,
    pub(crate) assembly_sha256: Sha256Digest,
    pub(crate) importer: ManagedImporter,
}

/// Starts the .NET runtime and loads every importer the runtime's assemblies
/// declare, in assembly order.
pub(crate) fn load_managed_importers(
    runtime: &ManagedImporterRuntime,
) -> Result<Vec<LoadedManagedImporter>, ManagedImporterLoadError> {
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
        let declarations = bootstrap.load_assembly(&path, &image).map_err(|detail| {
            ManagedImporterLoadError::LoadAssembly {
                path: path.clone(),
                detail,
            }
        })?;
        for declaration in declarations {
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
                        declaration.stage,
                    ),
                    bootstrap: Arc::clone(&bootstrap),
                },
            });
        }
    }
    Ok(loaded)
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ManagedImporterLoadError {
    #[error("failed to start the .NET runtime for managed importers: {0}")]
    Host(#[source] ScriptingError),
    #[error("managed importer assembly path `{path}` is not its canonical path")]
    NonCanonicalAssemblyPath { path: PathBuf },
    #[error("failed to read managed importer assembly `{path}`: {source}")]
    ReadAssembly {
        path: PathBuf,
        source: std::io::Error,
    },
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
    bootstrap: Arc<Bootstrap>,
}

impl Importer for ManagedImporter {
    fn metadata(&self) -> ImporterMetadata {
        self.metadata.clone()
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(
            self.metadata.algorithm_version.clone(),
        )?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let failed = |detail: String| {
            AssetRegistryError::Import(format!(
                "managed importer `{}` failed: {detail}",
                self.metadata.id
            ))
        };
        let result = self
            .bootstrap
            .import(self.handle, ctx.source_path())
            .map_err(failed)?;
        let mut outputs = Vec::new();
        for (output, data) in decode_outputs(&result).map_err(failed)? {
            let (asset_id, subasset) = match output.name {
                None => (ctx.asset_id(), None),
                Some(name) => (ctx.subasset_id(&name)?, Some(name)),
            };
            let output_path = ctx.output_path(asset_id);
            if let Some(parent) = Path::new(&output_path).parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&output_path, data)?;
            outputs.push(ImportOutput {
                asset_id,
                subasset,
                type_name: output.kind.type_name().to_string(),
                output_path,
                dependencies: Vec::new(),
            });
        }
        Ok(ImportResult { outputs })
    }
}

/// The managed bootstrap's entry points. The managed side keeps one result
/// buffer and one error at a time, so every call holds `gate` until it has
/// copied what it needs.
struct Bootstrap {
    load_assembly: LoadAssemblyFn,
    import: ImportFn,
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
        let resolve = |method: &str| -> Result<*mut c_void, ManagedImporterLoadError> {
            let pointer = host
                .runtime()
                .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, method)
                .map_err(ManagedImporterLoadError::Host)?;
            if pointer.is_null() {
                return Err(ManagedImporterLoadError::Host(
                    ScriptingError::FunctionNotFound {
                        type_name: BOOTSTRAP_TYPE.to_string(),
                        method_name: method.to_string(),
                    },
                ));
            }
            Ok(pointer)
        };
        // SAFETY: each pointer is a non-null `[UnmanagedCallersOnly]` method
        // of `AssetImportWorkerBootstrap` with exactly the signature it is
        // cast to, and stays valid while `host` lives.
        unsafe {
            Ok(Self {
                load_assembly: std::mem::transmute::<*mut c_void, LoadAssemblyFn>(resolve(
                    "LoadAssembly",
                )?),
                import: std::mem::transmute::<*mut c_void, ImportFn>(resolve("Import")?),
                free_result: std::mem::transmute::<*mut c_void, FreeResultFn>(resolve(
                    "FreeResult",
                )?),
                read_error: std::mem::transmute::<*mut c_void, ReadErrorFn>(resolve("ReadError")?),
                gate: Mutex::new(()),
                _host: host,
            })
        }
    }

    fn load_assembly(
        &self,
        path: &Path,
        image: &[u8],
    ) -> Result<Vec<ManagedImporterDeclaration>, String> {
        let path = path.to_string_lossy();
        let path_len = buffer_len(path.as_bytes())?;
        let image_len = buffer_len(image)?;
        let json = self.call(|result, result_len| {
            // SAFETY: both buffers outlive the call; the managed side copies them.
            unsafe {
                (self.load_assembly)(
                    path.as_ptr(),
                    path_len,
                    image.as_ptr(),
                    image_len,
                    result,
                    result_len,
                )
            }
        })?;
        serde_json::from_slice(&json)
            .map_err(|error| format!("managed importer declarations are malformed: {error}"))
    }

    fn import(&self, handle: i32, source_path: &str) -> Result<Vec<u8>, String> {
        let source_len = buffer_len(source_path.as_bytes())?;
        self.call(|result, result_len| {
            // SAFETY: the path outlives the call; the managed side copies it.
            unsafe { (self.import)(handle, source_path.as_ptr(), source_len, result, result_len) }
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
        // SAFETY: releases the pinned result, if any; the gate is still held.
        unsafe { (self.free_result)() };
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
            return format!(
                "the managed bootstrap failed with code {code}; its message changed while it was read"
            );
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

fn buffer_len(bytes: &[u8]) -> Result<i32, String> {
    i32::try_from(bytes.len()).map_err(|_| "a managed importer buffer exceeds 2 GiB".to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ManagedImporterDeclaration {
    handle: i32,
    id: String,
    algorithm_version: String,
    package: String,
    extensions: Vec<String>,
    stage: ImportStage,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportOutputsHeader {
    outputs: Vec<ImportOutputHeader>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportOutputHeader {
    name: Option<String>,
    kind: ImportOutputKind,
    length: usize,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ImportOutputKind {
    Text,
    Bytes,
}

impl ImportOutputKind {
    fn type_name(self) -> &'static str {
        match self {
            Self::Text => <acacia_loader::Text as acacia_core::Asset>::TYPE_NAME,
            Self::Bytes => <acacia_loader::Bytes as acacia_core::Asset>::TYPE_NAME,
        }
    }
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
    let header: ImportOutputsHeader =
        serde_json::from_slice(header).map_err(|error| malformed(&error.to_string()))?;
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
