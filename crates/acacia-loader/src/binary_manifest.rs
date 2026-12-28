//! Hand-rolled binary codec for the runtime manifest (`data/runtime.bin`).
//!
//! Mirrors [`crate::binary_catalog`]: a `MAGIC` tag, a `u32` version, then every
//! field written in declared order with the little-endian, length-prefixed,
//! bounds-checked primitives from [`acacia_binary::binary_io`]. Parsing rejects a bad
//! magic, an unknown version, unknown enum tags, and any trailing bytes.

use crate::engine::asset_error_from_binary;
use crate::error::AssetError;
use acacia_binary::binary_io;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::{
    BinaryError,
    binary_io::{checked_u16_len, checked_u32_len, write_opt_str, write_str, write_str_vec, write_u16, write_u32},
};

fn read_opt_str(bytes: &[u8], pos: &mut usize) -> Result<Option<String>, AssetError> {
    binary_io::read_opt_str(bytes, pos).map_err(asset_error_from_binary)
}

fn read_str<'a>(bytes: &'a [u8], pos: &mut usize) -> Result<&'a str, AssetError> {
    binary_io::read_str(bytes, pos).map_err(asset_error_from_binary)
}

fn read_str_vec(bytes: &[u8], pos: &mut usize) -> Result<Vec<String>, AssetError> {
    binary_io::read_str_vec(bytes, pos).map_err(asset_error_from_binary)
}

fn read_u16(bytes: &[u8], pos: &mut usize) -> Result<u16, AssetError> {
    binary_io::read_u16(bytes, pos).map_err(asset_error_from_binary)
}

fn read_u32(bytes: &[u8], pos: &mut usize) -> Result<u32, AssetError> {
    binary_io::read_u32(bytes, pos).map_err(asset_error_from_binary)
}
use acacia_core::{AssetId, DevicePreference, SoftwareAdapterPolicy};
use acacia_engine_identity::EngineBuildIdentity;
use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

// ---------------------------------------------------------------------------
// Binary format constants
// ---------------------------------------------------------------------------

const MAGIC: [u8; 4] = *b"ARUN";
const RUNTIME_MANIFEST_VERSION: u32 = 0;

// ---------------------------------------------------------------------------
// Binary enum tags
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", test))]
fn device_preference_to_u8(value: DevicePreference) -> u8 {
    match value {
        DevicePreference::Auto => 0,
        DevicePreference::Performance => 1,
        DevicePreference::Efficiency => 2,
    }
}

fn device_preference_from_u8(value: u8) -> Result<DevicePreference, AssetError> {
    match value {
        0 => Ok(DevicePreference::Auto),
        1 => Ok(DevicePreference::Performance),
        2 => Ok(DevicePreference::Efficiency),
        _ => Err(AssetError::Deserialize(format!(
            "binary manifest: unknown graphics preference tag: {value}"
        ))),
    }
}

#[cfg(any(feature = "authoring", test))]
fn software_adapter_to_u8(value: SoftwareAdapterPolicy) -> Result<u8, BinaryError> {
    match value {
        SoftwareAdapterPolicy::Forbid => Ok(0),
        SoftwareAdapterPolicy::Require => Ok(1),
        SoftwareAdapterPolicy::Allow => Err(BinaryError::Serialize(
            "binary manifest: software_adapter policy 'allow' is invalid in runtime manifests".to_string(),
        )),
    }
}

fn software_adapter_from_u8(value: u8) -> Result<SoftwareAdapterPolicy, AssetError> {
    match value {
        0 => Ok(SoftwareAdapterPolicy::Forbid),
        1 => Ok(SoftwareAdapterPolicy::Require),
        _ => Err(AssetError::Deserialize(format!(
            "binary manifest: unknown software adapter policy tag: {value}"
        ))),
    }
}

// ---------------------------------------------------------------------------
// Manifest types
// ---------------------------------------------------------------------------

/// Graphics section of the runtime manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicsManifest {
    pub device_preference: DevicePreference,
    pub software_adapter: SoftwareAdapterPolicy,
}

/// Baked runtime manifest stored at `data/runtime.bin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeManifest {
    pub engine_identity: EngineBuildIdentity,
    pub project_name: String,
    /// Stable save-data folder / browser storage key, decoupled from
    /// [`Self::project_name`].
    pub save_name: String,
    /// The startup world's source file, relative to the project.
    pub startup_world: Option<String>,
    /// The file it is packed to, relative to the data directory, by the rule
    /// of [`StartupWorldPaths`](crate::StartupWorldPaths).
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
    /// Sorted `(key, value)` launch values, `[launch]` in <name>.acaprj. The
    /// authoring encoder writes them in the given order, so its caller owns
    /// deterministic sorting. A key is any text here: the runtime holds the
    /// rule of a launch key and checks each one.
    pub launch: Vec<(String, String)>,
    pub renderers: RendererManifest,
}

/// The camera renderers a build compiled. The runtime decodes and merges them
/// at boot; there is no C#-at-boot renderer resolution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RendererManifest {
    /// Sorted by id. The authoring encoder writes them in the given order, so
    /// its caller owns deterministic sorting.
    pub renderers: Vec<BakedRenderer>,
    /// The renderer each camera kind draws with when its camera names none,
    /// at most one per kind. Each is a baked renderer, whose payload names
    /// its kind. A kind with none keeps its plugin-assembled pipeline.
    pub defaults: Vec<AssetId>,
    /// The renderers each quality level selects over these, in the order of
    /// the project's quality levels.
    pub quality_levels: Vec<BakedQualityLevel>,
}

/// What one quality level changes of the renderers a [`RendererManifest`]
/// selects. Everything it leaves out comes from the manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BakedQualityLevel {
    /// The default renderers of the level, each in place of the manifest's
    /// default of its kind.
    pub defaults: Vec<AssetId>,
    /// `(renderer, substitute)` pairs: a camera that names `renderer` draws
    /// with `substitute` at this level.
    pub substitutions: Vec<(AssetId, AssetId)>,
}

/// One renderer asset, compiled to a binary `acacia_render::AcaciaRendererConfig`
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
    write_str(&mut buf, &manifest.save_name)?;
    write_opt_str(&mut buf, manifest.startup_world.as_deref())?;
    write_opt_str(&mut buf, manifest.startup_node_bin.as_deref())?;
    write_str_vec(&mut buf, &manifest.engine_packages)?;
    write_str_vec(&mut buf, &manifest.project_settings)?;
    encode_graphics(&mut buf, &manifest.graphics)?;
    write_u32(&mut buf, manifest.max_save_slots);
    write_str(&mut buf, &manifest.persistence_encryption)?;
    write_str(&mut buf, &manifest.persistence_integrity)?;
    write_opt_str(&mut buf, manifest.persistence_secret_key_env.as_deref())?;
    write_str_vec(&mut buf, &manifest.embedded_native_plugins)?;

    write_str_pairs(&mut buf, &manifest.native_plugins, "native plugin count")?;
    write_str_pairs(&mut buf, &manifest.launch, "launch value count")?;

    write_str(&mut buf, manifest.engine_identity.version())?;
    write_str(&mut buf, manifest.engine_identity.commit())?;
    buf.push(u8::from(manifest.engine_identity.is_dirty()));
    encode_renderers(&mut buf, &manifest.renderers)?;

    Ok(buf)
}

/// Write the pair count, named `what` when it does not fit, then each pair.
#[cfg(any(feature = "authoring", test))]
fn write_str_pairs(buf: &mut Vec<u8>, pairs: &[(String, String)], what: &'static str) -> Result<(), BinaryError> {
    write_u16(buf, checked_u16_len(pairs.len(), what)?);
    for (key, value) in pairs {
        write_str(buf, key)?;
        write_str(buf, value)?;
    }
    Ok(())
}

/// Write the renderer count, each renderer's id and length-prefixed pipeline
/// payload, the defaults, then each quality level's defaults and
/// substitutions.
#[cfg(any(feature = "authoring", test))]
fn encode_renderers(buf: &mut Vec<u8>, renderers: &RendererManifest) -> Result<(), BinaryError> {
    write_u16(buf, checked_u16_len(renderers.renderers.len(), "renderer count")?);
    for renderer in &renderers.renderers {
        write_asset_id(buf, renderer.id);
        write_u32(buf, checked_u32_len(renderer.pipeline.len(), "renderer pipeline")?);
        buf.extend_from_slice(&renderer.pipeline);
    }
    write_asset_ids(buf, &renderers.defaults, "default renderer count")?;
    write_u16(
        buf,
        checked_u16_len(renderers.quality_levels.len(), "quality level count")?,
    );
    for level in &renderers.quality_levels {
        write_asset_ids(buf, &level.defaults, "quality level default count")?;
        write_u16(
            buf,
            checked_u16_len(level.substitutions.len(), "quality level substitution count")?,
        );
        for (renderer, substitute) in &level.substitutions {
            write_asset_id(buf, *renderer);
            write_asset_id(buf, *substitute);
        }
    }
    Ok(())
}

#[cfg(any(feature = "authoring", test))]
fn write_asset_id(buf: &mut Vec<u8>, id: AssetId) {
    buf.extend_from_slice(id.value().as_bytes());
}

#[cfg(any(feature = "authoring", test))]
fn write_asset_ids(buf: &mut Vec<u8>, ids: &[AssetId], what: &'static str) -> Result<(), BinaryError> {
    write_u16(buf, checked_u16_len(ids.len(), what)?);
    for id in ids {
        write_asset_id(buf, *id);
    }
    Ok(())
}

/// Read the renderers section written by [`encode_renderers`]. Every renderer
/// a default or a quality level names must be baked.
fn decode_renderers(bytes: &[u8], pos: &mut usize) -> Result<RendererManifest, AssetError> {
    let count = read_u16(bytes, pos)? as usize;
    let mut renderers = Vec::with_capacity(count);
    for _ in 0..count {
        let id = read_asset_id(bytes, pos)?;
        let len = read_u32(bytes, pos)? as usize;
        let pipeline = take(bytes, pos, len).ok_or_else(|| {
            AssetError::Deserialize("binary manifest: renderer pipeline payload length exceeds buffer".to_string())
        })?;
        renderers.push(BakedRenderer {
            id,
            pipeline: pipeline.to_vec(),
        });
    }
    let defaults = read_asset_ids(bytes, pos)?;
    let level_count = read_u16(bytes, pos)? as usize;
    let mut quality_levels = Vec::with_capacity(level_count);
    for _ in 0..level_count {
        let defaults = read_asset_ids(bytes, pos)?;
        let substitution_count = read_u16(bytes, pos)? as usize;
        let mut substitutions = Vec::with_capacity(substitution_count);
        for _ in 0..substitution_count {
            substitutions.push((read_asset_id(bytes, pos)?, read_asset_id(bytes, pos)?));
        }
        quality_levels.push(BakedQualityLevel {
            defaults,
            substitutions,
        });
    }
    let manifest = RendererManifest {
        renderers,
        defaults,
        quality_levels,
    };
    let named = manifest
        .defaults
        .iter()
        .chain(manifest.quality_levels.iter().flat_map(|level| {
            level.defaults.iter().chain(
                level
                    .substitutions
                    .iter()
                    .flat_map(|(renderer, substitute)| [renderer, substitute]),
            )
        }));
    for id in named {
        if manifest.pipeline(*id).is_none() {
            return Err(AssetError::Deserialize(format!(
                "binary manifest: renderer {id} is named but not baked"
            )));
        }
    }
    Ok(manifest)
}

fn read_asset_ids(bytes: &[u8], pos: &mut usize) -> Result<Vec<AssetId>, AssetError> {
    let count = read_u16(bytes, pos)? as usize;
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        ids.push(read_asset_id(bytes, pos)?);
    }
    Ok(ids)
}

fn read_asset_id(bytes: &[u8], pos: &mut usize) -> Result<AssetId, AssetError> {
    let raw = take(bytes, pos, 16).ok_or_else(|| {
        AssetError::Deserialize("binary manifest: unexpected end of buffer reading renderer id".to_string())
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
fn encode_graphics(buf: &mut Vec<u8>, graphics: &GraphicsManifest) -> Result<(), BinaryError> {
    buf.push(device_preference_to_u8(graphics.device_preference));
    buf.push(software_adapter_to_u8(graphics.software_adapter)?);
    Ok(())
}

// ---------------------------------------------------------------------------
// Deserialise
// ---------------------------------------------------------------------------

/// Parse a binary runtime manifest from raw bytes.
pub fn from_bytes(bytes: &[u8]) -> Result<RuntimeManifest, AssetError> {
    let mut pos = 0usize;

    if bytes.len() < 4 {
        return Err(AssetError::Deserialize("binary manifest: file too short".to_string()));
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
    let save_name = read_str(bytes, &mut pos)?.to_owned();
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

    let native_plugins = read_str_pairs(bytes, &mut pos)?;
    let launch = read_str_pairs(bytes, &mut pos)?;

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
        save_name,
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
        launch,
        renderers,
    })
}

/// Read the pairs written by [`write_str_pairs`].
fn read_str_pairs(bytes: &[u8], pos: &mut usize) -> Result<Vec<(String, String)>, AssetError> {
    let count = read_u16(bytes, pos)? as usize;
    let mut pairs = Vec::with_capacity(count);
    for _ in 0..count {
        let key = read_str(bytes, pos)?.to_owned();
        let value = read_str(bytes, pos)?.to_owned();
        pairs.push((key, value));
    }
    Ok(pairs)
}

fn decode_graphics(bytes: &[u8], pos: &mut usize) -> Result<GraphicsManifest, AssetError> {
    let device_preference = device_preference_from_u8(read_tag(bytes, pos)?)?;
    let software_adapter = software_adapter_from_u8(read_tag(bytes, pos)?)?;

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
