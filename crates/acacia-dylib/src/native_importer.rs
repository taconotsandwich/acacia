use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use crate::abi::ABI_V1;
use crate::error::DylibError;
use crate::registry::LoadedLibrary;

pub const NATIVE_IMPORTER_MANIFEST_SYMBOL: &[u8] = b"_acacia_importers\0";

pub const NATIVE_IMPORTER_STAGE_SOURCE: u32 = 0;
pub const NATIVE_IMPORTER_STAGE_AGGREGATE: u32 = 1;

pub const NATIVE_IMPORTER_RESPONSE_OK: u32 = 0;
pub const NATIVE_IMPORTER_RESPONSE_ERROR: u32 = 1;

const MAX_IMPORTER_COUNT: usize = 4_096;
const MAX_EXTENSION_COUNT: usize = 4_096;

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

// Safety: `NativeBytes` is only shared as an immutable view. Its producer owns
// the backing storage and must uphold the lifetime documented above.
unsafe impl Send for NativeBytes {}
unsafe impl Sync for NativeBytes {}

pub type NativeImporterCallback =
    unsafe extern "C-unwind" fn(request: NativeBytes) -> NativeImporterResponse;
pub type NativeImporterReleaseCallback =
    unsafe extern "C-unwind" fn(response: NativeImporterResponse);
pub type NativeImporterManifestCallback = unsafe extern "C-unwind" fn() -> NativeImporterManifest;

/// One native importer declaration stored in static plugin memory.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeImporterDeclaration {
    pub id: NativeBytes,
    pub algorithm_version: NativeBytes,
    pub package: NativeBytes,
    pub extensions: *const NativeBytes,
    pub extension_count: usize,
    pub stage: u32,
    pub analyze: Option<NativeImporterCallback>,
    pub fingerprint_salt: Option<NativeImporterCallback>,
    pub import: Option<NativeImporterCallback>,
}

// Safety: declarations and all metadata they reference are immutable static
// plugin data. Callback pointers are immutable as well.
unsafe impl Send for NativeImporterDeclaration {}
unsafe impl Sync for NativeImporterDeclaration {}

/// Optional importer capability returned by `_acacia_importers()`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeImporterManifest {
    pub abi_version: u64,
    pub importers: *const NativeImporterDeclaration,
    pub importer_count: usize,
    pub release_response: Option<NativeImporterReleaseCallback>,
}

unsafe impl Send for NativeImporterManifest {}
unsafe impl Sync for NativeImporterManifest {}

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
    pub context: *mut std::ffi::c_void,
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
            context: std::ptr::null_mut(),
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
pub unsafe extern "C-unwind" fn release_owned_native_importer_response(
    response: NativeImporterResponse,
) {
    if !response.context.is_null() {
        drop(unsafe { Box::from_raw(response.context.cast::<Vec<u8>>()) });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeImporterStage {
    Source,
    Aggregate,
}

/// A validated native importer declaration whose library is kept resident.
#[derive(Clone)]
pub struct LoadedNativeImporter {
    library: Arc<LoadedLibrary>,
    id: String,
    algorithm_version: String,
    package: String,
    extensions: Vec<String>,
    stage: NativeImporterStage,
    analyze: NativeImporterCallback,
    fingerprint_salt: NativeImporterCallback,
    import: NativeImporterCallback,
    release_response: NativeImporterReleaseCallback,
}

impl fmt::Debug for LoadedNativeImporter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LoadedNativeImporter")
            .field("library", &self.library.metadata().name)
            .field("id", &self.id)
            .field("algorithm_version", &self.algorithm_version)
            .field("package", &self.package)
            .field("extensions", &self.extensions)
            .field("stage", &self.stage)
            .finish_non_exhaustive()
    }
}

impl LoadedNativeImporter {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn algorithm_version(&self) -> &str {
        &self.algorithm_version
    }

    pub fn package(&self) -> &str {
        &self.package
    }

    pub fn extensions(&self) -> &[String] {
        &self.extensions
    }

    pub fn stage(&self) -> NativeImporterStage {
        self.stage
    }

    pub fn library_name(&self) -> &str {
        &self.library.metadata().name
    }

    pub fn invoke_analyze(&self, request: &[u8]) -> Result<Vec<u8>, DylibError> {
        self.invoke("analyze", self.analyze, request)
    }

    pub fn invoke_fingerprint_salt(&self, request: &[u8]) -> Result<Vec<u8>, DylibError> {
        self.invoke("fingerprint_salt", self.fingerprint_salt, request)
    }

    pub fn invoke_import(&self, request: &[u8]) -> Result<Vec<u8>, DylibError> {
        self.invoke("import", self.import, request)
    }

    fn invoke(
        &self,
        operation: &'static str,
        callback: NativeImporterCallback,
        request: &[u8],
    ) -> Result<Vec<u8>, DylibError> {
        let response = catch_unwind(AssertUnwindSafe(|| unsafe {
            callback(NativeBytes::from_slice(request))
        }))
        .map_err(|_| DylibError::NativeImporterCallbackPanic {
            library: self.library.metadata().name.clone(),
            importer: self.id.clone(),
            operation,
        })?;

        let payload = copy_response_payload(&response).map_err(|reason| {
            DylibError::InvalidNativeImporterResponse {
                library: self.library.metadata().name.clone(),
                importer: self.id.clone(),
                operation,
                reason,
            }
        });

        let release_result = catch_unwind(AssertUnwindSafe(|| unsafe {
            (self.release_response)(response)
        }))
        .map_err(|_| DylibError::NativeImporterReleasePanic {
            library: self.library.metadata().name.clone(),
            importer: self.id.clone(),
            operation,
        });

        release_result?;
        let payload = payload?;

        match response.status {
            NATIVE_IMPORTER_RESPONSE_OK => Ok(payload),
            NATIVE_IMPORTER_RESPONSE_ERROR => {
                let message = String::from_utf8(payload).map_err(|_| {
                    DylibError::InvalidNativeImporterResponse {
                        library: self.library.metadata().name.clone(),
                        importer: self.id.clone(),
                        operation,
                        reason: "error payload is not UTF-8".to_owned(),
                    }
                })?;
                Err(DylibError::NativeImporterCallFailed {
                    library: self.library.metadata().name.clone(),
                    importer: self.id.clone(),
                    operation,
                    message,
                })
            }
            status => Err(DylibError::InvalidNativeImporterResponse {
                library: self.library.metadata().name.clone(),
                importer: self.id.clone(),
                operation,
                reason: format!("unknown response status {status}"),
            }),
        }
    }
}

pub(crate) fn load_native_importers(
    library: Arc<LoadedLibrary>,
) -> Result<Option<Vec<LoadedNativeImporter>>, DylibError> {
    let manifest_callback = unsafe {
        library.symbol_value::<NativeImporterManifestCallback>(NATIVE_IMPORTER_MANIFEST_SYMBOL)
    }?;
    let Some(manifest_callback) = manifest_callback else {
        return Ok(None);
    };

    let manifest =
        catch_unwind(AssertUnwindSafe(|| unsafe { manifest_callback() })).map_err(|_| {
            DylibError::NativeImporterManifestPanic {
                library: library.metadata().name.clone(),
            }
        })?;

    validate_manifest(Arc::clone(&library), manifest).map(Some)
}

fn validate_manifest(
    library: Arc<LoadedLibrary>,
    manifest: NativeImporterManifest,
) -> Result<Vec<LoadedNativeImporter>, DylibError> {
    let library_name = library.metadata().name.clone();
    if manifest.abi_version != ABI_V1 {
        return Err(DylibError::NativeImporterAbiMismatch {
            library: library_name,
            expected: ABI_V1,
            got: manifest.abi_version,
        });
    }
    if manifest.importer_count == 0 {
        return Err(invalid_capability(
            &library,
            "capability declares zero importers",
        ));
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
        return Err(invalid_capability(
            &library,
            "importer declaration pointer is null",
        ));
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

    let declarations =
        unsafe { std::slice::from_raw_parts(manifest.importers, manifest.importer_count) };
    let mut importers = Vec::with_capacity(declarations.len());
    for (index, declaration) in declarations.iter().enumerate() {
        importers.push(validate_declaration(
            Arc::clone(&library),
            release_response,
            index,
            declaration,
        )?);
    }
    Ok(importers)
}

fn validate_declaration(
    library: Arc<LoadedLibrary>,
    release_response: NativeImporterReleaseCallback,
    index: usize,
    declaration: &NativeImporterDeclaration,
) -> Result<LoadedNativeImporter, DylibError> {
    let id = copy_utf8(declaration.id).map_err(|reason| {
        invalid_capability(
            &library,
            format!("importer {index} has invalid id: {reason}"),
        )
    })?;
    let algorithm_version = copy_utf8(declaration.algorithm_version).map_err(|reason| {
        invalid_capability(
            &library,
            format!("importer {index} has invalid algorithm version: {reason}"),
        )
    })?;
    let package = copy_utf8(declaration.package).map_err(|reason| {
        invalid_capability(
            &library,
            format!("importer {index} has invalid package: {reason}"),
        )
    })?;

    if declaration.extension_count > MAX_EXTENSION_COUNT {
        return Err(invalid_capability(
            &library,
            format!(
                "importer {index} extension count {} exceeds limit {MAX_EXTENSION_COUNT}",
                declaration.extension_count
            ),
        ));
    }
    if declaration.extension_count > 0 && declaration.extensions.is_null() {
        return Err(invalid_capability(
            &library,
            format!("importer {index} extension pointer is null"),
        ));
    }
    if declaration.extension_count > 0 && !declaration.extensions.is_aligned() {
        return Err(invalid_capability(
            &library,
            format!("importer {index} extension pointer is misaligned"),
        ));
    }

    let extension_bytes = if declaration.extension_count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(declaration.extensions, declaration.extension_count) }
    };
    let mut extensions = Vec::with_capacity(extension_bytes.len());
    for (extension_index, extension) in extension_bytes.iter().enumerate() {
        extensions.push(copy_utf8(*extension).map_err(|reason| {
            invalid_capability(
                &library,
                format!("importer {index} extension {extension_index} is invalid: {reason}"),
            )
        })?);
    }

    let stage = match declaration.stage {
        NATIVE_IMPORTER_STAGE_SOURCE => NativeImporterStage::Source,
        NATIVE_IMPORTER_STAGE_AGGREGATE => NativeImporterStage::Aggregate,
        stage => {
            return Err(invalid_capability(
                &library,
                format!("importer {index} has unknown stage {stage}"),
            ));
        }
    };
    let analyze = declaration.analyze.ok_or_else(|| {
        invalid_capability(
            &library,
            format!("importer {index} analyze callback is null"),
        )
    })?;
    let fingerprint_salt = declaration.fingerprint_salt.ok_or_else(|| {
        invalid_capability(
            &library,
            format!("importer {index} fingerprint_salt callback is null"),
        )
    })?;
    let import = declaration.import.ok_or_else(|| {
        invalid_capability(
            &library,
            format!("importer {index} import callback is null"),
        )
    })?;

    Ok(LoadedNativeImporter {
        library,
        id,
        algorithm_version,
        package,
        extensions,
        stage,
        analyze,
        fingerprint_salt,
        import,
        release_response,
    })
}

fn invalid_capability(library: &LoadedLibrary, reason: impl Into<String>) -> DylibError {
    DylibError::InvalidNativeImporterCapability {
        library: library.metadata().name.clone(),
        reason: reason.into(),
    }
}

fn copy_utf8(bytes: NativeBytes) -> Result<String, String> {
    let bytes = copy_bytes(bytes)?;
    String::from_utf8(bytes).map_err(|_| "bytes are not UTF-8".to_owned())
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
    Ok(unsafe { std::slice::from_raw_parts(bytes.data, bytes.len) }.to_vec())
}
