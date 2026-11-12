//! Hand-rolled binary codec for the runtime manifest (`data/runtime.bin`).
//!
//! Mirrors [`crate::binary_catalog`]: a `MAGIC` tag, a `u32` version, then every
//! field written in declared order with the little-endian, length-prefixed,
//! bounds-checked primitives from [`acacia_binary::binary_io`]. Parsing rejects a bad
//! magic, an unknown version, unknown enum tags, and any trailing bytes.

use crate::error::AssetError;
use acacia_binary::binary_io::{read_opt_str, read_str, read_str_vec, read_u16, read_u32};
#[cfg(any(feature = "authoring", test))]
use acacia_binary::{
    BinaryError,
    binary_io::{
        checked_u16_len, checked_u32_len, write_opt_str, write_str, write_str_vec, write_u16,
        write_u32,
    },
};
use acacia_core::AssetId;
use acacia_engine_identity::EngineBuildIdentity;
use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

// ---------------------------------------------------------------------------
// Binary format constants
// ---------------------------------------------------------------------------

const MAGIC: [u8; 4] = *b"ARUN";
const RUNTIME_MANIFEST_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

/// Adapter power preference requested during device selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsPreference {
    Auto,
    Performance,
    Efficiency,
}

impl GraphicsPreference {
    #[cfg(any(feature = "authoring", test))]
    fn as_u8(self) -> u8 {
        match self {
            GraphicsPreference::Auto => 0,
            GraphicsPreference::Performance => 1,
            GraphicsPreference::Efficiency => 2,
        }
    }

    fn from_u8(value: u8) -> Result<Self, AssetError> {
        match value {
            0 => Ok(GraphicsPreference::Auto),
            1 => Ok(GraphicsPreference::Performance),
            2 => Ok(GraphicsPreference::Efficiency),
            _ => Err(AssetError::Deserialize(format!(
                "binary manifest: unknown graphics preference tag: {value}"
            ))),
        }
    }
}

/// Policy for accepting a software (CPU) rendering adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoftwareAdapterPolicy {
    Forbid,
    Require,
}

impl SoftwareAdapterPolicy {
    #[cfg(any(feature = "authoring", test))]
    fn as_u8(self) -> u8 {
        match self {
            SoftwareAdapterPolicy::Forbid => 0,
            SoftwareAdapterPolicy::Require => 1,
        }
    }

    fn from_u8(value: u8) -> Result<Self, AssetError> {
        match value {
            0 => Ok(SoftwareAdapterPolicy::Forbid),
            1 => Ok(SoftwareAdapterPolicy::Require),
            _ => Err(AssetError::Deserialize(format!(
                "binary manifest: unknown software adapter policy tag: {value}"
            ))),
        }
    }
}

// ---------------------------------------------------------------------------
// Manifest types
// ---------------------------------------------------------------------------

/// Graphics section of the runtime manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicsManifest {
    pub device_preference: GraphicsPreference,
    pub software_adapter: SoftwareAdapterPolicy,
}

/// Baked runtime manifest stored at `data/runtime.bin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeManifest {
    pub engine_identity: EngineBuildIdentity,
    pub project_name: String,
    pub startup_world: Option<String>,
    pub startup_node_bin: Option<String>,
    pub engine_packages: Vec<String>,
    pub project_settings: Vec<String>,
    pub graphics: GraphicsManifest,
    pub max_save_slots: u32,
    pub persistence_encryption: String,
    pub persistence_integrity: String,
    pub persistence_secret_key_env: Option<String>,
    pub embedded_native_plugins: Vec<String>,
    /// Sorted `(key, value)` native plugin pairs. The authoring encoder writes
    /// them in the given order, so its caller owns deterministic sorting.
    pub native_plugins: Vec<(String, String)>,
    pub renderers: RendererManifest,
}

/// The camera renderers a build compiled. The runtime decodes and merges them
/// at boot; there is no C#-at-boot renderer resolution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RendererManifest {
    /// Sorted by id. The authoring encoder writes them in the given order, so
    /// its caller owns deterministic sorting.
    pub renderers: Vec<BakedRenderer>,
    /// The renderer a Camera3D that names none draws with. `None` keeps the
    /// plugin-assembled default pipeline.
    pub default_camera3d: Option<AssetId>,
    /// The renderer a Camera2D that names none draws with.
    pub default_camera2d: Option<AssetId>,
}

/// One renderer asset, compiled to a binary `acacia_render::PipelineConfig`
/// payload at build time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BakedRenderer {
    pub id: AssetId,
    pub pipeline: Vec<u8>,
}

impl RendererManifest {
    /// The baked pipeline payload of renderer `id`.
    pub fn pipeline(&self, id: AssetId) -> Option<&[u8]> {
        self.renderers
            .iter()
            .find(|renderer| renderer.id == id)
            .map(|renderer| renderer.pipeline.as_slice())
    }
}

// ---------------------------------------------------------------------------
// Serialise
// ---------------------------------------------------------------------------

/// Serialize `manifest` into the binary runtime manifest format.
///
/// Returns [`BinaryError::Length`] when a string, list, or renderer pipeline is
/// too long for its length prefix.
#[cfg(any(feature = "authoring", test))]
pub fn encode(manifest: &RuntimeManifest) -> Result<Vec<u8>, BinaryError> {
    let mut buf: Vec<u8> = Vec::new();

    buf.extend_from_slice(&MAGIC);
    write_u32(&mut buf, RUNTIME_MANIFEST_VERSION);

    write_str(&mut buf, &manifest.project_name)?;
    write_opt_str(&mut buf, manifest.startup_world.as_deref())?;
    write_opt_str(&mut buf, manifest.startup_node_bin.as_deref())?;
    write_str_vec(&mut buf, &manifest.engine_packages)?;
    write_str_vec(&mut buf, &manifest.project_settings)?;
    encode_graphics(&mut buf, &manifest.graphics);
    write_u32(&mut buf, manifest.max_save_slots);
    write_str(&mut buf, &manifest.persistence_encryption)?;
    write_str(&mut buf, &manifest.persistence_integrity)?;
    write_opt_str(&mut buf, manifest.persistence_secret_key_env.as_deref())?;
    write_str_vec(&mut buf, &manifest.embedded_native_plugins)?;

    write_u16(
        &mut buf,
        checked_u16_len(manifest.native_plugins.len(), "native plugin count")?,
    );
    for (key, value) in &manifest.native_plugins {
        write_str(&mut buf, key)?;
        write_str(&mut buf, value)?;
    }

    write_str(&mut buf, manifest.engine_identity.version())?;
    write_str(&mut buf, manifest.engine_identity.commit())?;
    buf.push(u8::from(manifest.engine_identity.is_dirty()));
    encode_renderers(&mut buf, &manifest.renderers)?;

    Ok(buf)
}

/// Write the renderer count, each renderer's id and length-prefixed pipeline
/// payload, then the optional Camera3D and Camera2D defaults.
#[cfg(any(feature = "authoring", test))]
fn encode_renderers(buf: &mut Vec<u8>, renderers: &RendererManifest) -> Result<(), BinaryError> {
    write_u16(
        buf,
        checked_u16_len(renderers.renderers.len(), "renderer count")?,
    );
    for renderer in &renderers.renderers {
        buf.extend_from_slice(renderer.id.uuid().as_bytes());
        write_u32(
            buf,
            checked_u32_len(renderer.pipeline.len(), "renderer pipeline")?,
        );
        buf.extend_from_slice(&renderer.pipeline);
    }
    write_opt_asset_id(buf, renderers.default_camera3d);
    write_opt_asset_id(buf, renderers.default_camera2d);
    Ok(())
}

#[cfg(any(feature = "authoring", test))]
fn write_opt_asset_id(buf: &mut Vec<u8>, id: Option<AssetId>) {
    match id {
        Some(id) => {
            buf.push(1);
            buf.extend_from_slice(id.uuid().as_bytes());
        }
        None => buf.push(0),
    }
}

/// Read the renderers written by [`encode_renderers`]. A default must name a
/// baked renderer.
fn decode_renderers(bytes: &[u8], pos: &mut usize) -> Result<RendererManifest, AssetError> {
    let count = read_u16(bytes, pos)? as usize;
    let mut renderers = Vec::with_capacity(count);
    for _ in 0..count {
        let id = read_asset_id(bytes, pos)?;
        let len = read_u32(bytes, pos)? as usize;
        let pipeline = take(bytes, pos, len).ok_or_else(|| {
            AssetError::Deserialize(
                "binary manifest: renderer pipeline payload length exceeds buffer".to_string(),
            )
        })?;
        renderers.push(BakedRenderer {
            id,
            pipeline: pipeline.to_vec(),
        });
    }
    let manifest = RendererManifest {
        renderers,
        default_camera3d: read_opt_asset_id(bytes, pos)?,
        default_camera2d: read_opt_asset_id(bytes, pos)?,
    };
    for (kind, default) in [
        ("Camera3D", manifest.default_camera3d),
        ("Camera2D", manifest.default_camera2d),
    ] {
        if let Some(id) = default.filter(|id| manifest.pipeline(*id).is_none()) {
            return Err(AssetError::Deserialize(format!(
                "binary manifest: default {kind} renderer {id} is not baked"
            )));
        }
    }
    Ok(manifest)
}

fn read_opt_asset_id(bytes: &[u8], pos: &mut usize) -> Result<Option<AssetId>, AssetError> {
    match read_tag(bytes, pos)? {
        0 => Ok(None),
        1 => read_asset_id(bytes, pos).map(Some),
        tag => Err(AssetError::Deserialize(format!(
            "binary manifest: invalid default renderer presence tag {tag}"
        ))),
    }
}

fn read_asset_id(bytes: &[u8], pos: &mut usize) -> Result<AssetId, AssetError> {
    let raw = take(bytes, pos, 16).ok_or_else(|| {
        AssetError::Deserialize(
            "binary manifest: unexpected end of buffer reading renderer id".to_string(),
        )
    })?;
    let raw: [u8; 16] = raw.try_into().expect("take returns exactly 16 bytes");
    Ok(AssetId::from_uuid(uuid::Uuid::from_bytes(raw)))
}

/// Take the next `len` bytes, or `None` when fewer remain.
fn take<'a>(bytes: &'a [u8], pos: &mut usize, len: usize) -> Option<&'a [u8]> {
    let end = pos.checked_add(len).filter(|end| *end <= bytes.len())?;
    let taken = &bytes[*pos..end];
    *pos = end;
    Some(taken)
}

#[cfg(any(feature = "authoring", test))]
fn encode_graphics(buf: &mut Vec<u8>, graphics: &GraphicsManifest) {
    buf.push(graphics.device_preference.as_u8());
    buf.push(graphics.software_adapter.as_u8());
}

// ---------------------------------------------------------------------------
// Deserialise
// ---------------------------------------------------------------------------

/// Parse a binary runtime manifest from raw bytes.
pub fn from_bytes(bytes: &[u8]) -> Result<RuntimeManifest, AssetError> {
    let mut pos = 0usize;

    if bytes.len() < 4 {
        return Err(AssetError::Deserialize(
            "binary manifest: file too short".to_string(),
        ));
    }
    let magic: [u8; 4] = bytes[0..4].try_into().unwrap();
    pos += 4;
    if magic != MAGIC {
        return Err(AssetError::Deserialize(format!(
            "binary manifest: invalid magic {magic:?}, expected {MAGIC:?}"
        )));
    }

    let version = read_u32(bytes, &mut pos)?;
    if version != RUNTIME_MANIFEST_VERSION {
        return Err(AssetError::UnsupportedManifestVersion {
            found: version,
            expected: RUNTIME_MANIFEST_VERSION,
        });
    }

    let project_name = read_str(bytes, &mut pos)?.to_owned();
    let startup_world = read_opt_str(bytes, &mut pos)?;
    let startup_node_bin = read_opt_str(bytes, &mut pos)?;
    let engine_packages = read_str_vec(bytes, &mut pos)?;
    let project_settings = read_str_vec(bytes, &mut pos)?;
    let graphics = decode_graphics(bytes, &mut pos)?;
    let max_save_slots = read_u32(bytes, &mut pos)?;
    let persistence_encryption = read_str(bytes, &mut pos)?.to_owned();
    let persistence_integrity = read_str(bytes, &mut pos)?.to_owned();
    let persistence_secret_key_env = read_opt_str(bytes, &mut pos)?;
    let embedded_native_plugins = read_str_vec(bytes, &mut pos)?;

    let plugin_count = read_u16(bytes, &mut pos)? as usize;
    let mut native_plugins = Vec::with_capacity(plugin_count);
    for _ in 0..plugin_count {
        let key = read_str(bytes, &mut pos)?.to_owned();
        let value = read_str(bytes, &mut pos)?.to_owned();
        native_plugins.push((key, value));
    }

    let engine_version = read_str(bytes, &mut pos)?.to_owned();
    let engine_commit = read_str(bytes, &mut pos)?.to_owned();
    let engine_dirty = match read_tag(bytes, &mut pos)? {
        0 => false,
        1 => true,
        tag => {
            return Err(AssetError::Deserialize(format!(
                "binary manifest: invalid engine dirty tag {tag}"
            )));
        }
    };
    let engine_identity = EngineBuildIdentity::new(engine_version, engine_commit, engine_dirty)
        .map_err(|error| AssetError::Deserialize(format!("binary manifest: {error}")))?;
    let renderers = decode_renderers(bytes, &mut pos)?;

    if pos != bytes.len() {
        return Err(AssetError::Deserialize(format!(
            "binary manifest: {} trailing bytes",
            bytes.len() - pos
        )));
    }

    Ok(RuntimeManifest {
        engine_identity,
        project_name,
        startup_world,
        startup_node_bin,
        engine_packages,
        project_settings,
        graphics,
        max_save_slots,
        persistence_encryption,
        persistence_integrity,
        persistence_secret_key_env,
        embedded_native_plugins,
        native_plugins,
        renderers,
    })
}

fn decode_graphics(bytes: &[u8], pos: &mut usize) -> Result<GraphicsManifest, AssetError> {
    let device_preference = GraphicsPreference::from_u8(read_tag(bytes, pos)?)?;
    let software_adapter = SoftwareAdapterPolicy::from_u8(read_tag(bytes, pos)?)?;

    Ok(GraphicsManifest {
        device_preference,
        software_adapter,
    })
}

/// Read a single enum tag byte, bounds-checked like the other primitives.
fn read_tag(bytes: &[u8], pos: &mut usize) -> Result<u8, AssetError> {
    match bytes.get(*pos).copied() {
        Some(value) => {
            *pos += 1;
            Ok(value)
        }
        None => Err(AssetError::Deserialize(
            "binary manifest: unexpected end of buffer reading enum tag".to_string(),
        )),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/binary_manifest/mod.rs"]
mod tests;
