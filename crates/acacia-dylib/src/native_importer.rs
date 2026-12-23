use alloc::sync::Arc;
use core::fmt;
use core::marker::PhantomData;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;
use std::sync::OnceLock;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportValidateSettingsRequest, Importer, ImporterCatalogEntry, ImporterDeclaration, ImporterImplementation,
    ImporterMetadata, ImporterRequest, ImporterResponse, ImporterSettingsSchema, Sha256Digest, invoke_importer,
};
use acacia_import_protocol::{
    decode_importer_request, decode_importer_response, encode_importer_request, encode_importer_response,
    validate_operation_match,
};

use crate::error::DylibError;
use crate::registry::LoadedLibrary;

pub const NATIVE_IMPORTER_MANIFEST_SYMBOL: &[u8] = b"_acacia_importers\0";

/// The ABI version a native importer manifest declares.
pub const NATIVE_IMPORTER_ABI: u64 = 0;

pub const NATIVE_IMPORTER_RESPONSE_OK: u32 = 0;
pub const NATIVE_IMPORTER_RESPONSE_ERROR: u32 = 1;

const MAX_IMPORTER_COUNT: usize = 4_096;

/// A borrowed byte slice crossing the native importer ABI.
///
/// Request bytes remain valid only for the duration of the callback. Manifest
/// metadata must remain valid while the plugin library is loaded. Response
/// bytes remain owned by the plugin until its release callback is invoked.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeBytes {
    pub data: *const u8,
    pub len: usize,
}

impl NativeBytes {
    pub const fn from_static(bytes: &'static [u8]) -> Self {
        Self {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }

    fn from_slice(bytes: &[u8]) -> Self {
        Self {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }
}

pub type NativeImporterCallback = unsafe extern "C-unwind" fn(request: NativeBytes) -> NativeImporterResponse;
pub type NativeImporterReleaseCallback = unsafe extern "C-unwind" fn(response: NativeImporterResponse);
pub type NativeImporterManifestCallback = unsafe extern "C-unwind" fn() -> NativeImporterManifest;

/// One native importer declaration stored in static plugin memory.
///
/// Its raw pointers keep it `!Send` and `!Sync`, so a plugin declares its
/// declaration array as a `const` slice rather than a `static`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeImporterDeclaration {
    pub declaration: NativeBytes,
    pub invoke: Option<NativeImporterCallback>,
}

/// Optional importer capability returned by `_acacia_importers()`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeImporterManifest {
    pub abi_version: u64,
    pub importers: *const NativeImporterDeclaration,
    pub importer_count: usize,
    pub release_response: Option<NativeImporterReleaseCallback>,
}

/// Plugin-owned callback response.
///
/// The host copies `payload` and then calls the manifest's release callback
/// exactly once with this complete value, regardless of status or validation
/// outcome. `context` is opaque to the host.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeImporterResponse {
    pub status: u32,
    pub payload: NativeBytes,
    pub context: *mut core::ffi::c_void,
}

impl NativeImporterResponse {
    pub fn success(payload: Vec<u8>) -> Self {
        Self::owned(NATIVE_IMPORTER_RESPONSE_OK, payload)
    }

    pub fn failure(message: impl Into<String>) -> Self {
        Self::owned(NATIVE_IMPORTER_RESPONSE_ERROR, message.into().into_bytes())
    }

    fn owned(status: u32, payload: Vec<u8>) -> Self {
        let payload = Box::new(payload);
        let response = Self {
            status,
            payload: NativeBytes {
                data: payload.as_ptr(),
                len: payload.len(),
            },
            context: core::ptr::null_mut(),
        };
        Self {
            context: Box::into_raw(payload).cast(),
            ..response
        }
    }
}

/// Releases a response constructed by [`NativeImporterResponse::success`] or
/// [`NativeImporterResponse::failure`].
///
/// # Safety
/// `response.context` must be null or the untouched context returned by one of
/// those constructors, and this function must be called at most once for it.
pub unsafe extern "C-unwind" fn release_owned_native_importer_response(response: NativeImporterResponse) {
    if !response.context.is_null() {
        // SAFETY: the caller promises a non-null context is the untouched
        // Box<Vec<u8>> pointer `owned` leaked, released at most once.
        drop(unsafe { Box::from_raw(response.context.cast::<Vec<u8>>()) });
    }
}

/// The importer manifest of a plugin that `#[asset_importer]` declares: one
/// importer, `T`, a fresh `T::default()` for each request.
///
/// Its declaration is built from `metadata()` and `settings_schema()` the
/// first time the host asks for the manifest and kept while the library is
/// loaded. The host validates it, so a bad id or extension is refused when the
/// library loads, with the reason.
pub struct NativeImporterExport<T> {
    declaration: OnceLock<ExportedDeclaration>,
    importer: PhantomData<fn() -> T>,
}

impl<T: Importer + Default> NativeImporterExport<T> {
    pub const fn new() -> Self {
        Self {
            declaration: OnceLock::new(),
            importer: PhantomData,
        }
    }

    /// The manifest the plugin's `_acacia_importers` returns.
    pub fn manifest(&'static self) -> NativeImporterManifest {
        let declaration = self
            .declaration
            .get_or_init(|| ExportedDeclaration::new(declaration_json(&T::default()), answer_request::<T>));
        NativeImporterManifest {
            abi_version: NATIVE_IMPORTER_ABI,
            importers: &declaration.0,
            importer_count: 1,
            release_response: Some(release_owned_native_importer_response),
        }
    }
}

impl<T: Importer + Default> Default for NativeImporterExport<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// A declaration whose JSON bytes are leaked for the life of the library.
struct ExportedDeclaration(NativeImporterDeclaration);

// SAFETY: the declaration points at leaked bytes that are never written and at
// a function; sharing it across threads only reads them.
unsafe impl Send for ExportedDeclaration {}
// SAFETY: as for `Send`: nothing behind the pointers is ever written.
unsafe impl Sync for ExportedDeclaration {}

impl ExportedDeclaration {
    fn new(json: Vec<u8>, invoke: NativeImporterCallback) -> Self {
        Self(NativeImporterDeclaration {
            declaration: NativeBytes::from_static(Vec::leak(json)),
            invoke: Some(invoke),
        })
    }
}

/// The declaration JSON `decode_declaration` reads, unvalidated.
fn declaration_json(importer: &dyn Importer) -> Vec<u8> {
    // The host refuses an empty declaration as invalid JSON.
    declaration_value(importer)
        .and_then(|declaration| serde_json::to_vec(&declaration))
        .unwrap_or_default()
}

fn declaration_value(importer: &dyn Importer) -> serde_json::Result<serde_json::Value> {
    let mut fields = serde_json::Map::new();
    fields.insert("metadata".to_owned(), serde_json::to_value(importer.metadata())?);
    fields.insert(
        "settings_schema".to_owned(),
        serde_json::to_value(importer.settings_schema())?,
    );
    Ok(serde_json::Value::Object(fields))
}

/// The callback of an exported importer: answers one host request with a
/// fresh `T`.
///
/// # Safety
/// `request` must point to `request.len` bytes that stay valid for the call, as
/// [`NativeBytes`] documents for requests.
unsafe extern "C-unwind" fn answer_request<T: Importer + Default>(request: NativeBytes) -> NativeImporterResponse {
    let answer = copy_bytes(request).and_then(|request| answer_payload(&T::default(), &request));
    match answer {
        Ok(payload) => NativeImporterResponse::success(payload),
        Err(message) => NativeImporterResponse::failure(message),
    }
}

fn answer_payload(importer: &dyn Importer, request: &[u8]) -> Result<Vec<u8>, String> {
    let request = decode_importer_request(request).map_err(|error| error.to_string())?;
    let response = invoke_importer(importer, request).map_err(|error| error.to_string())?;
    encode_importer_response(&response).map_err(|error| error.to_string())
}

/// A validated native importer declaration whose library is kept resident.
#[derive(Clone)]
pub struct LoadedNativeImporter {
    library: Arc<LoadedLibrary>,
    library_sha256: Sha256Digest,
    catalog_entry: ImporterCatalogEntry,
    invoke: NativeImporterCallback,
    release_response: NativeImporterReleaseCallback,
}

impl fmt::Debug for LoadedNativeImporter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LoadedNativeImporter")
            .field("library", &self.library.metadata().name)
            .field("library_sha256", &self.library_sha256)
            .field("catalog_entry", &self.catalog_entry)
            .finish_non_exhaustive()
    }
}

impl LoadedNativeImporter {
    pub fn catalog_entry(&self) -> &ImporterCatalogEntry {
        &self.catalog_entry
    }

    pub fn library_name(&self) -> &str {
        &self.library.metadata().name
    }

    pub fn library_sha256(&self) -> &Sha256Digest {
        &self.library_sha256
    }

    pub fn implementation(&self) -> &ImporterImplementation {
        self.catalog_entry.implementation()
    }

    pub fn invoke(&self, request: &ImporterRequest) -> Result<ImporterResponse, DylibError> {
        let operation = request_operation(request);
        let request_payload =
            encode_importer_request(request).map_err(|error| DylibError::InvalidNativeImporterRequest {
                library: self.library.metadata().name.clone(),
                importer: self.catalog_entry.metadata().id.clone(),
                operation,
                reason: error.to_string(),
            })?;
        let response_payload = self.invoke_payload(operation, &request_payload)?;
        let response =
            decode_importer_response(&response_payload).map_err(|error| DylibError::InvalidNativeImporterResponse {
                library: self.library.metadata().name.clone(),
                importer: self.catalog_entry.metadata().id.clone(),
                operation,
                reason: error.to_string(),
            })?;
        validate_operation_match(request, &response).map_err(|error| DylibError::InvalidNativeImporterResponse {
            library: self.library.metadata().name.clone(),
            importer: self.catalog_entry.metadata().id.clone(),
            operation,
            reason: error.to_string(),
        })?;
        Ok(response)
    }

    fn invoke_payload(&self, operation: &'static str, request: &[u8]) -> Result<Vec<u8>, DylibError> {
        // SAFETY: invoke came from a manifest that passed validate_manifest,
        // the library it points into stays loaded through self.library, and
        // the request bytes outlive the call, as NativeBytes requires.
        let response = catch_unwind(AssertUnwindSafe(|| unsafe {
            (self.invoke)(NativeBytes::from_slice(request))
        }))
        .map_err(|_| DylibError::NativeImporterCallbackPanic {
            library: self.library.metadata().name.clone(),
            importer: self.catalog_entry.metadata().id.clone(),
            operation,
        })?;

        let payload = copy_response_payload(&response).map_err(|reason| DylibError::InvalidNativeImporterResponse {
            library: self.library.metadata().name.clone(),
            importer: self.catalog_entry.metadata().id.clone(),
            operation,
            reason,
        });

        // SAFETY: release_response is the same manifest's callback, kept
        // loaded through self.library; it gets this response exactly once,
        // after the payload copy above.
        let release_result =
            catch_unwind(AssertUnwindSafe(|| unsafe { (self.release_response)(response) })).map_err(|_| {
                DylibError::NativeImporterReleasePanic {
                    library: self.library.metadata().name.clone(),
                    importer: self.catalog_entry.metadata().id.clone(),
                    operation,
                }
            });

        release_result?;
        let payload = payload?;

        match response.status {
            NATIVE_IMPORTER_RESPONSE_OK => Ok(payload),
            NATIVE_IMPORTER_RESPONSE_ERROR => {
                let message = String::from_utf8(payload).map_err(|_| DylibError::InvalidNativeImporterResponse {
                    library: self.library.metadata().name.clone(),
                    importer: self.catalog_entry.metadata().id.clone(),
                    operation,
                    reason: "error payload is not UTF-8".to_owned(),
                })?;
                Err(DylibError::NativeImporterCallFailed {
                    library: self.library.metadata().name.clone(),
                    importer: self.catalog_entry.metadata().id.clone(),
                    operation,
                    message,
                })
            }
            status => Err(DylibError::InvalidNativeImporterResponse {
                library: self.library.metadata().name.clone(),
                importer: self.catalog_entry.metadata().id.clone(),
                operation,
                reason: format!("unknown response status {status}"),
            }),
        }
    }

    fn invoke_for_importer(&self, request: ImporterRequest) -> Result<ImporterResponse, AssetRegistryError> {
        self.invoke(&request)
            .map_err(|error| AssetRegistryError::Import(error.to_string()))
    }

    fn unexpected_response(&self, operation: &str, response: ImporterResponse) -> AssetRegistryError {
        AssetRegistryError::Import(format!(
            "native importer '{}' from plugin '{}' returned {response:?} for {operation}",
            self.catalog_entry.metadata().id,
            self.library_name(),
        ))
    }
}

impl Importer for LoadedNativeImporter {
    fn metadata(&self) -> ImporterMetadata {
        self.catalog_entry.metadata().clone()
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        self.catalog_entry.settings_schema().clone()
    }

    fn validate_settings(&self, request: &ImportValidateSettingsRequest) -> Result<(), AssetRegistryError> {
        match self.invoke_for_importer(ImporterRequest::ValidateSettings(request.clone()))? {
            ImporterResponse::SettingsValidated => Ok(()),
            response => Err(self.unexpected_response("validate_settings", response)),
        }
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        match self.invoke_for_importer(ImporterRequest::Analyze(request.clone()))? {
            ImporterResponse::Analyzed(analysis) => Ok(analysis),
            response => Err(self.unexpected_response("analyze", response)),
        }
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        match self.invoke_for_importer(ImporterRequest::Execute(request.clone()))? {
            ImporterResponse::Executed(result) => Ok(result),
            response => Err(self.unexpected_response("execute", response)),
        }
    }
}

pub(crate) fn load_native_importers(
    library: Arc<LoadedLibrary>,
    engine_identity: String,
    expected_package: String,
    library_sha256: Sha256Digest,
) -> Result<Option<Vec<LoadedNativeImporter>>, DylibError> {
    // SAFETY: the native importer ABI exports _acacia_importers as
    // `unsafe extern "C-unwind" fn() -> NativeImporterManifest`, exactly
    // NativeImporterManifestCallback, and library keeps it loaded.
    let manifest_callback =
        unsafe { library.symbol_value::<NativeImporterManifestCallback>(NATIVE_IMPORTER_MANIFEST_SYMBOL) }?;
    let Some(manifest_callback) = manifest_callback else {
        return Ok(None);
    };

    let manifest =
        // SAFETY: the callback takes no arguments, and library keeps its code
        // loaded for the call.
        catch_unwind(AssertUnwindSafe(|| unsafe { manifest_callback() })).map_err(|_| {
            DylibError::NativeImporterManifestPanic {
                library: library.metadata().name.clone(),
            }
        })?;

    validate_manifest(
        Arc::clone(&library),
        manifest,
        engine_identity,
        expected_package,
        library_sha256,
    )
    .map(Some)
}

fn validate_manifest(
    library: Arc<LoadedLibrary>,
    manifest: NativeImporterManifest,
    engine_identity: String,
    expected_package: String,
    library_sha256: Sha256Digest,
) -> Result<Vec<LoadedNativeImporter>, DylibError> {
    let library_name = library.metadata().name.clone();
    if manifest.abi_version != NATIVE_IMPORTER_ABI {
        return Err(DylibError::NativeImporterAbiMismatch {
            library: library_name,
            expected: NATIVE_IMPORTER_ABI,
            got: manifest.abi_version,
        });
    }
    if manifest.importer_count == 0 {
        return Err(invalid_capability(&library, "capability declares zero importers"));
    }
    if manifest.importer_count > MAX_IMPORTER_COUNT {
        return Err(invalid_capability(
            &library,
            format!(
                "importer count {} exceeds limit {MAX_IMPORTER_COUNT}",
                manifest.importer_count
            ),
        ));
    }
    if manifest.importers.is_null() {
        return Err(invalid_capability(&library, "importer declaration pointer is null"));
    }
    if !manifest.importers.is_aligned() {
        return Err(invalid_capability(
            &library,
            "importer declaration pointer is misaligned",
        ));
    }
    let release_response = manifest
        .release_response
        .ok_or_else(|| invalid_capability(&library, "response release callback is null"))?;

    // SAFETY: the pointer is non-null and aligned and the count is in
    // 1..=MAX_IMPORTER_COUNT (checked above); the ABI keeps manifest data
    // valid while the library, held through library, stays loaded.
    let declarations = unsafe { core::slice::from_raw_parts(manifest.importers, manifest.importer_count) };
    declarations
        .iter()
        .enumerate()
        .map(|(index, declaration)| {
            validate_declaration(
                Arc::clone(&library),
                release_response,
                index,
                declaration,
                &engine_identity,
                &expected_package,
                &library_sha256,
            )
        })
        .collect()
}

fn validate_declaration(
    library: Arc<LoadedLibrary>,
    release_response: NativeImporterReleaseCallback,
    index: usize,
    declaration: &NativeImporterDeclaration,
    engine_identity: &str,
    expected_package: &str,
    library_sha256: &Sha256Digest,
) -> Result<LoadedNativeImporter, DylibError> {
    let importer_declaration = decode_declaration(declaration.declaration).map_err(|reason| {
        invalid_capability(&library, format!("importer {index} has invalid declaration: {reason}"))
    })?;
    if importer_declaration.metadata().package != expected_package {
        return Err(invalid_capability(
            &library,
            format!(
                "importer {index} declares package '{}', expected host package '{expected_package}'",
                importer_declaration.metadata().package
            ),
        ));
    }
    let implementation = ImporterImplementation::Native {
        library_sha256: library_sha256.clone(),
    };
    let catalog_entry =
        ImporterCatalogEntry::new(importer_declaration, implementation, engine_identity).map_err(|reason| {
            invalid_capability(
                &library,
                format!("importer {index} has invalid host provenance: {reason}"),
            )
        })?;
    let invoke = declaration
        .invoke
        .ok_or_else(|| invalid_capability(&library, format!("importer {index} invoke callback is null")))?;

    Ok(LoadedNativeImporter {
        library,
        library_sha256: library_sha256.clone(),
        catalog_entry,
        invoke,
        release_response,
    })
}

fn decode_declaration(bytes: NativeBytes) -> Result<ImporterDeclaration, String> {
    let bytes = copy_bytes(bytes)?;
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

fn request_operation(request: &ImporterRequest) -> &'static str {
    match request {
        ImporterRequest::ValidateSettings(_) => "validate_settings",
        ImporterRequest::Analyze(_) => "analyze",
        ImporterRequest::Execute(_) => "execute",
    }
}

fn invalid_capability(library: &LoadedLibrary, reason: impl Into<String>) -> DylibError {
    DylibError::InvalidNativeImporterCapability {
        library: library.metadata().name.clone(),
        reason: reason.into(),
    }
}

fn copy_response_payload(response: &NativeImporterResponse) -> Result<Vec<u8>, String> {
    copy_bytes(response.payload)
}

fn copy_bytes(bytes: NativeBytes) -> Result<Vec<u8>, String> {
    if bytes.len == 0 {
        return Ok(Vec::new());
    }
    if bytes.data.is_null() {
        return Err("non-empty byte slice has a null pointer".to_owned());
    }
    if bytes.len > isize::MAX as usize {
        return Err("byte slice length exceeds isize::MAX".to_owned());
    }
    // SAFETY: the pointer is non-null and the length is at most isize::MAX
    // (checked above); NativeBytes keeps request and manifest bytes valid for
    // the callback or library lifetime, and response bytes until the release
    // callback, which runs only after this copy.
    Ok(unsafe { core::slice::from_raw_parts(bytes.data, bytes.len) }.to_vec())
}

#[cfg(test)]
#[path = "tests/native_importer/mod.rs"]
mod tests;
