//! Content-verified per-unit disk cache for project shaders and materials.
//!
//! Files live under `<cache_dir>`:
//! - `shaders/v0/<prefix>/<sha256>.bin`
//! - `material-shaders/v0/<prefix>/<sha256>.bin`
//! - `material-instances/v0/<prefix>/<sha256>.bin`
//!
//! Each file carries a fixed magic header, version, key digest, payload length,
//! payload bytes, and trailing SHA-256 footer written atomically via
//! [`acacia_paths::durable_fs::replace`]. Any corrupt, truncated, or mismatched
//! entry is discarded and treated as a cache miss.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::{AssetId, ShaderBackend};
use acacia_gpu::ShaderArtifactPackage;
use acacia_render::material::{MATERIAL_INSTANCE_SCHEMA, MATERIAL_SHADER_SCHEMA, MaterialInstance, MaterialShader};
use acacia_rhi::BackendId;
use acacia_shader::{ShaderLibrary, VariantKey};
use acacia_shader_aot::{compiler_fingerprint, project_shader_abi_digest, sha256_hash_field};
use sha2::{Digest, Sha256};

const CACHE_MAGIC: &[u8; 8] = b"ACASHC00";
const CACHE_VERSION: u32 = 0;
const HEADER_LEN: usize = 8 + 4 + 32 + 8;
const FOOTER_LEN: usize = 32;
const MIN_FRAME_LEN: usize = HEADER_LEN + FOOTER_LEN;
const MAX_CACHE_ENTRY_BYTES: usize = 128 * 1024 * 1024;

const SHADER_KIND_RUNTIME: u8 = 0;
const SHADER_KIND_BUILD_ONLY: u8 = 1;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

pub(super) enum CachedShaderUnit {
    BuildOnly {
        interface_digest: [u8; 32],
    },
    Runtime {
        interface_digest: [u8; 32],
        shader_bytes: Vec<u8>,
        package: ShaderArtifactPackage,
    },
}

pub(super) struct CachedMaterialShaderUnit {
    pub compiled: MaterialShader,
    pub compiled_bytes: Vec<u8>,
}

pub(super) struct CachedMaterialInstanceUnit {
    pub compiled: MaterialInstance,
    pub compiled_bytes: Vec<u8>,
}

/// Stable fingerprint of this crate's material-shader and material-instance
/// compiler code and schema versions, cached once per process.
pub(super) fn material_compiler_fingerprint() -> [u8; 32] {
    static FINGERPRINT: OnceLock<[u8; 32]> = OnceLock::new();
    *FINGERPRINT.get_or_init(|| {
        let mut hasher = Sha256::new();
        sha256_hash_field(&mut hasher, b"acacia-material-compiler-fingerprint-v1");
        sha256_hash_field(&mut hasher, &MATERIAL_SHADER_SCHEMA.to_le_bytes());
        sha256_hash_field(&mut hasher, &MATERIAL_INSTANCE_SCHEMA.to_le_bytes());
        for (name, bytes) in [
            ("declared_inputs.rs", include_bytes!("../declared_inputs.rs").as_slice()),
            (
                "acacia-shader/src/material_inputs.rs",
                include_bytes!("../../../acacia-shader/src/material_inputs.rs").as_slice(),
            ),
            (
                "acacia-shader/src/reserved_names.rs",
                include_bytes!("../../../acacia-shader/src/reserved_names.rs").as_slice(),
            ),
            (
                "acacia-shader/src/wgsl_text.rs",
                include_bytes!("../../../acacia-shader/src/wgsl_text.rs").as_slice(),
            ),
            ("material_shader.rs", include_bytes!("../material_shader.rs").as_slice()),
            (
                "material_shader/passes.rs",
                include_bytes!("../material_shader/passes.rs").as_slice(),
            ),
            (
                "material_shader/properties.rs",
                include_bytes!("../material_shader/properties.rs").as_slice(),
            ),
            (
                "material_shader/visibility.rs",
                include_bytes!("../material_shader/visibility.rs").as_slice(),
            ),
            (
                "material_instance.rs",
                include_bytes!("../material_instance.rs").as_slice(),
            ),
            ("surfaces.rs", include_bytes!("../surfaces.rs").as_slice()),
        ] {
            sha256_hash_field(&mut hasher, name.as_bytes());
            sha256_hash_field(&mut hasher, bytes);
        }
        hasher.finalize().into()
    })
}

/// The key of one variant of the program `program_digest` names on `backend`.
pub(super) fn shader_unit_key(
    variant_key: &VariantKey,
    program_digest: [u8; 32],
    backend: ShaderBackend,
    metal_fingerprint: Option<[u8; 32]>,
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-shader-unit-v1");
    sha256_hash_field(&mut hasher, &compiler_fingerprint());
    sha256_hash_field(&mut hasher, &project_shader_abi_digest());
    sha256_hash_field(&mut hasher, variant_key.shader.as_bytes());
    sha256_hash_field(&mut hasher, &program_digest);
    sha256_hash_field(&mut hasher, &(variant_key.defines.len() as u64).to_le_bytes());
    for define in &variant_key.defines {
        sha256_hash_field(&mut hasher, define.as_bytes());
    }
    sha256_hash_field(&mut hasher, backend.name().as_bytes());
    if backend == ShaderBackend::Metal {
        sha256_hash_field(&mut hasher, &metal_fingerprint.unwrap_or([0; 32]));
    }
    hasher.finalize().into()
}

pub(super) fn material_shader_unit_key(raw_bytes: &[u8], target_program_digest: [u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-material-shader-unit-v1");
    sha256_hash_field(&mut hasher, &compiler_fingerprint());
    sha256_hash_field(&mut hasher, &material_compiler_fingerprint());
    sha256_hash_field(&mut hasher, &project_shader_abi_digest());
    sha256_hash_field(&mut hasher, raw_bytes);
    sha256_hash_field(&mut hasher, &target_program_digest);
    hasher.finalize().into()
}

pub(super) fn material_instance_unit_key(raw_bytes: &[u8], shader_descriptor_digest: [u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-material-instance-unit-v1");
    sha256_hash_field(&mut hasher, &compiler_fingerprint());
    sha256_hash_field(&mut hasher, &material_compiler_fingerprint());
    sha256_hash_field(&mut hasher, raw_bytes);
    sha256_hash_field(&mut hasher, &shader_descriptor_digest);
    hasher.finalize().into()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn hash_shader_effective_input(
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

pub(super) fn hash_shader_preprocess_failure(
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

pub(super) fn backend_id(backend: ShaderBackend) -> BackendId {
    match backend {
        ShaderBackend::Wgpu => BackendId::WGPU,
        ShaderBackend::Metal => BackendId::METAL,
        ShaderBackend::Ash => BackendId::VULKAN,
    }
}

pub(super) fn load_shader_unit(
    cache_dir: &Path,
    key: [u8; 32],
    expected_variant: &VariantKey,
    backend: ShaderBackend,
) -> Option<CachedShaderUnit> {
    let path = unit_path(cache_dir, "shaders", key);
    let payload = read_frame(&path, key)?;
    match decode_shader_unit(&payload, expected_variant, backend) {
        Some(unit) => Some(unit),
        None => {
            discard_corrupt_file(&path);
            None
        }
    }
}

pub(super) fn save_shader_unit(
    cache_dir: &Path,
    key: [u8; 32],
    variant_key: &VariantKey,
    unit: &CachedShaderUnit,
) -> Result<(), String> {
    let payload = encode_shader_unit(variant_key, unit)?;
    let path = unit_path(cache_dir, "shaders", key);
    write_frame(&path, key, &payload)
}

pub(super) fn load_material_shader_unit(
    cache_dir: &Path,
    key: [u8; 32],
    expected_abi_digest: [u8; 32],
    expected_interface_digest: [u8; 32],
    expected_wgsl_id: AssetId,
) -> Option<CachedMaterialShaderUnit> {
    let path = unit_path(cache_dir, "material-shaders", key);
    let payload = read_frame(&path, key)?;
    match decode_material_shader_unit(
        &payload,
        expected_abi_digest,
        expected_interface_digest,
        expected_wgsl_id,
    ) {
        Some(unit) => Some(unit),
        None => {
            discard_corrupt_file(&path);
            None
        }
    }
}

pub(super) fn save_material_shader_unit(
    cache_dir: &Path,
    key: [u8; 32],
    descriptor_digest: [u8; 32],
    compiled_bytes: &[u8],
) -> Result<(), String> {
    let payload = encode_digest_and_bytes(descriptor_digest, compiled_bytes)?;
    let path = unit_path(cache_dir, "material-shaders", key);
    write_frame(&path, key, &payload)
}

pub(super) fn load_material_instance_unit(
    cache_dir: &Path,
    key: [u8; 32],
    expected_shader_descriptor_digest: [u8; 32],
    expected_material_shader_id: AssetId,
) -> Option<CachedMaterialInstanceUnit> {
    let path = unit_path(cache_dir, "material-instances", key);
    let payload = read_frame(&path, key)?;
    match decode_material_instance_unit(&payload, expected_shader_descriptor_digest, expected_material_shader_id) {
        Some(unit) => Some(unit),
        None => {
            discard_corrupt_file(&path);
            None
        }
    }
}

pub(super) fn save_material_instance_unit(
    cache_dir: &Path,
    key: [u8; 32],
    value_digest: [u8; 32],
    compiled_bytes: &[u8],
) -> Result<(), String> {
    let payload = encode_digest_and_bytes(value_digest, compiled_bytes)?;
    let path = unit_path(cache_dir, "material-instances", key);
    write_frame(&path, key, &payload)
}

pub(super) fn decode_compiled_material_shader(bytes: &[u8]) -> Result<MaterialShader, String> {
    let value = acacia_binary::binary_value::decode(bytes).map_err(|error| error.to_string())?;
    acacia_binary::from_value(value).map_err(|error| error.to_string())
}

pub(super) fn decode_compiled_material_instance(bytes: &[u8]) -> Result<MaterialInstance, String> {
    let value = acacia_binary::binary_value::decode(bytes).map_err(|error| error.to_string())?;
    acacia_binary::from_value(value).map_err(|error| error.to_string())
}

pub(super) fn encode_compiled_material_shader(shader: &MaterialShader) -> Result<Vec<u8>, String> {
    let value = acacia_binary::to_value(shader).map_err(|error| error.to_string())?;
    acacia_binary::binary_value::encode(&value).map_err(|error| error.to_string())
}

pub(super) fn encode_compiled_material_instance(instance: &MaterialInstance) -> Result<Vec<u8>, String> {
    let value = acacia_binary::to_value(instance).map_err(|error| error.to_string())?;
    acacia_binary::binary_value::encode(&value).map_err(|error| error.to_string())
}

fn unit_path(cache_dir: &Path, category: &str, key: [u8; 32]) -> PathBuf {
    let hex = hex_digest(&key);
    cache_dir
        .join(category)
        .join("v0")
        .join(&hex[..2])
        .join(format!("{hex}.bin"))
}

fn hex_digest(digest: &[u8; 32]) -> String {
    let mut output = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    output
}

fn encode_shader_unit(variant_key: &VariantKey, unit: &CachedShaderUnit) -> Result<Vec<u8>, String> {
    let mut payload = Vec::new();
    match unit {
        CachedShaderUnit::BuildOnly { interface_digest } => {
            payload.push(SHADER_KIND_BUILD_ONLY);
            payload.extend_from_slice(interface_digest);
        }
        CachedShaderUnit::Runtime {
            interface_digest,
            shader_bytes,
            package,
        } => {
            let mut single = ShaderLibrary::new();
            single
                .insert(variant_key.clone(), package.clone())
                .map_err(|error| error.to_string())?;
            let library_bytes = single.encode().map_err(|error| error.to_string())?;
            payload.push(SHADER_KIND_RUNTIME);
            payload.extend_from_slice(interface_digest);
            write_sized_bytes(&mut payload, shader_bytes)?;
            write_sized_bytes(&mut payload, &library_bytes)?;
        }
    }
    Ok(payload)
}

fn decode_shader_unit(
    payload: &[u8],
    expected_variant: &VariantKey,
    backend: ShaderBackend,
) -> Option<CachedShaderUnit> {
    let mut cursor = payload;
    let kind = read_u8(&mut cursor)?;
    let interface_digest = read_digest(&mut cursor)?;
    if interface_digest == [0; 32] {
        return None;
    }
    match kind {
        SHADER_KIND_BUILD_ONLY => {
            if !cursor.is_empty() {
                return None;
            }
            Some(CachedShaderUnit::BuildOnly { interface_digest })
        }
        SHADER_KIND_RUNTIME => {
            let shader_bytes = read_sized_bytes(&mut cursor)?.to_vec();
            let library_bytes = read_sized_bytes(&mut cursor)?;
            if !cursor.is_empty() {
                return None;
            }
            let shader = acacia_shader::engine::decode_shader(&shader_bytes).ok()?;
            if acacia_shader::engine::shader_key(&shader) != expected_variant {
                return None;
            }
            let library = ShaderLibrary::decode(library_bytes).ok()?;
            if library.len() != 1 {
                return None;
            }
            let package = library.package(expected_variant).ok()?.clone();
            if package.artifacts().len() != 1 {
                return None;
            }
            let descriptor = &package.artifacts()[0];
            if descriptor.artifact.backend != backend_id(backend) || descriptor.interface_digest != interface_digest {
                return None;
            }
            Some(CachedShaderUnit::Runtime {
                interface_digest,
                shader_bytes,
                package,
            })
        }
        _ => None,
    }
}

fn encode_digest_and_bytes(digest: [u8; 32], bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut payload = Vec::with_capacity(32 + 4 + bytes.len());
    payload.extend_from_slice(&digest);
    write_sized_bytes(&mut payload, bytes)?;
    Ok(payload)
}

fn decode_material_shader_unit(
    payload: &[u8],
    expected_abi_digest: [u8; 32],
    expected_interface_digest: [u8; 32],
    expected_wgsl_id: AssetId,
) -> Option<CachedMaterialShaderUnit> {
    let mut cursor = payload;
    let descriptor_digest = read_digest(&mut cursor)?;
    let compiled_bytes = read_sized_bytes(&mut cursor)?.to_vec();
    if !cursor.is_empty() || descriptor_digest == [0; 32] {
        return None;
    }
    let compiled = decode_compiled_material_shader(&compiled_bytes).ok()?;
    if compiled.descriptor_digest != descriptor_digest
        || compiled.abi_digest != expected_abi_digest
        || compiled.interface_digest != expected_interface_digest
        || compiled.shader.id() != expected_wgsl_id
    {
        return None;
    }
    Some(CachedMaterialShaderUnit {
        compiled,
        compiled_bytes,
    })
}

fn decode_material_instance_unit(
    payload: &[u8],
    expected_shader_descriptor_digest: [u8; 32],
    expected_material_shader_id: AssetId,
) -> Option<CachedMaterialInstanceUnit> {
    let mut cursor = payload;
    let value_digest = read_digest(&mut cursor)?;
    let compiled_bytes = read_sized_bytes(&mut cursor)?.to_vec();
    if !cursor.is_empty() || value_digest == [0; 32] {
        return None;
    }
    let compiled = decode_compiled_material_instance(&compiled_bytes).ok()?;
    if acacia_render::engine::material_instance_value_digest(&compiled) != value_digest
        || acacia_render::engine::material_instance_shader_descriptor_digest(&compiled)
            != expected_shader_descriptor_digest
        || acacia_render::engine::material_instance_shader(&compiled).id() != expected_material_shader_id
    {
        return None;
    }
    Some(CachedMaterialInstanceUnit {
        compiled,
        compiled_bytes,
    })
}

fn read_frame(path: &Path, expected_key: [u8; 32]) -> Option<Vec<u8>> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(_) => return None,
    };
    if !metadata.is_file() || metadata.len() > (MAX_CACHE_ENTRY_BYTES + MIN_FRAME_LEN) as u64 {
        discard_corrupt_file(path);
        return None;
    }
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => return None,
    };
    if bytes.len() < MIN_FRAME_LEN || bytes.len() > MAX_CACHE_ENTRY_BYTES + MIN_FRAME_LEN || &bytes[..8] != CACHE_MAGIC
    {
        discard_corrupt_file(path);
        return None;
    }
    let version = u32::from_le_bytes(bytes[8..12].try_into().expect("4-byte version"));
    if version != CACHE_VERSION || bytes[12..44] != expected_key {
        discard_corrupt_file(path);
        return None;
    }
    let payload_len = u64::from_le_bytes(bytes[44..52].try_into().expect("8-byte length"));
    let body_end = bytes.len() - FOOTER_LEN;
    if payload_len != (body_end - HEADER_LEN) as u64 {
        discard_corrupt_file(path);
        return None;
    }
    let expected_footer = Sha256::digest(&bytes[..body_end]);
    if expected_footer[..] != bytes[body_end..] {
        discard_corrupt_file(path);
        return None;
    }
    Some(bytes[HEADER_LEN..body_end].to_vec())
}

fn write_frame(destination: &Path, key: [u8; 32], payload: &[u8]) -> Result<(), String> {
    if payload.len() > MAX_CACHE_ENTRY_BYTES {
        return Err(format!(
            "shader cache entry {} exceeds maximum size ({} bytes)",
            destination.display(),
            payload.len()
        ));
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| format!("shader cache path {} has no parent directory", destination.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("failed to create shader cache directory {}: {error}", parent.display()))?;

    let mut frame = Vec::with_capacity(MIN_FRAME_LEN + payload.len());
    frame.extend_from_slice(CACHE_MAGIC);
    frame.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    frame.extend_from_slice(&key);
    frame.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    frame.extend_from_slice(payload);
    let footer = Sha256::digest(&frame);
    frame.extend_from_slice(&footer);

    let file_name = destination
        .file_name()
        .ok_or_else(|| format!("shader cache path {} has no file name", destination.display()))?;
    let sequence = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(file_name);
    temp_name.push(format!(".tmp-{}-{sequence}", std::process::id()));
    let temp_path = parent.join(temp_name);

    let write_result = (|| -> std::io::Result<()> {
        {
            let mut file = OpenOptions::new().write(true).create_new(true).open(&temp_path)?;
            file.write_all(&frame)?;
        }
        acacia_paths::durable_fs::replace(&temp_path, destination)
    })();

    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp_path);
        if read_frame(destination, key).is_some() {
            return Ok(());
        }
        return Err(format!(
            "failed to write shader cache entry {}: {error}",
            destination.display()
        ));
    }
    Ok(())
}

fn discard_corrupt_file(path: &Path) {
    let _ = fs::remove_file(path);
}

fn write_sized_bytes(output: &mut Vec<u8>, bytes: &[u8]) -> Result<(), String> {
    let len = u32::try_from(bytes.len()).map_err(|_| "shader cache payload slice exceeds u32".to_string())?;
    output.extend_from_slice(&len.to_le_bytes());
    output.extend_from_slice(bytes);
    Ok(())
}

fn read_u8(cursor: &mut &[u8]) -> Option<u8> {
    let (&byte, rest) = cursor.split_first()?;
    *cursor = rest;
    Some(byte)
}

fn read_digest(cursor: &mut &[u8]) -> Option<[u8; 32]> {
    if cursor.len() < 32 {
        return None;
    }
    let (head, rest) = cursor.split_at(32);
    *cursor = rest;
    head.try_into().ok()
}

fn read_sized_bytes<'a>(cursor: &mut &'a [u8]) -> Option<&'a [u8]> {
    if cursor.len() < 4 {
        return None;
    }
    let (len_bytes, rest) = cursor.split_at(4);
    let len = u32::from_le_bytes(len_bytes.try_into().ok()?) as usize;
    if rest.len() < len {
        return None;
    }
    let (slice, tail) = rest.split_at(len);
    *cursor = tail;
    Some(slice)
}

pub(super) fn shader_variant_key(asset_id: AssetId) -> VariantKey {
    VariantKey::new(format!("project://{asset_id}"), BTreeSet::new())
}
