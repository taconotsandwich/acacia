//! Hand-rolled binary codec for the runtime manifest (`data/runtime.bin`).
//!
//! Mirrors [`crate::binary_catalog`]: a `MAGIC` tag, a `u32` version, then every
//! field written in declared order with the little-endian, length-prefixed,
//! bounds-checked primitives from [`crate::binary_io`]. Parsing rejects a bad
//! magic, an unknown version, unknown enum tags, and any trailing bytes.

use crate::binary_io::{
    read_opt_f32, read_opt_str, read_opt_u32, read_str, read_str_vec, read_u16, read_u32,
    write_opt_f32, write_opt_str, write_opt_u32, write_str, write_str_vec, write_u16, write_u32,
};
use crate::error::AssetError;

// ---------------------------------------------------------------------------
// Binary format constants
// ---------------------------------------------------------------------------

const MAGIC: [u8; 4] = *b"AMAN";
const RUNTIME_MANIFEST_V1: u32 = 1;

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
    AllowFallback,
    Require,
}

impl SoftwareAdapterPolicy {
    fn as_u8(self) -> u8 {
        match self {
            SoftwareAdapterPolicy::Forbid => 0,
            SoftwareAdapterPolicy::AllowFallback => 1,
            SoftwareAdapterPolicy::Require => 2,
        }
    }

    fn from_u8(value: u8) -> Result<Self, AssetError> {
        match value {
            0 => Ok(SoftwareAdapterPolicy::Forbid),
            1 => Ok(SoftwareAdapterPolicy::AllowFallback),
            2 => Ok(SoftwareAdapterPolicy::Require),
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
    pub backend: String,
    pub device_preference: GraphicsPreference,
    pub software_adapter: SoftwareAdapterPolicy,
    pub adapter_index: Option<u32>,
}

/// Baked runtime manifest: the binary replacement for `data/runtime.toml`.
///
/// `Eq` is intentionally not derived: the `isometric_angle` and `y_sort_scale`
/// `f32` fields only implement `PartialEq`.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeManifest {
    pub project_name: String,
    pub startup_world: Option<String>,
    pub startup_node_bin: Option<String>,
    pub engine_packages: Vec<String>,
    pub project_settings: Vec<String>,
    pub graphics: GraphicsManifest,
    pub isometric_angle: Option<f32>,
    pub y_sort_scale: Option<f32>,
    pub max_save_slots: u32,
    pub persistence_encryption: String,
    pub persistence_integrity: String,
    pub persistence_secret_key_env: Option<String>,
    pub static_native_plugins: Vec<String>,
    /// Sorted `(key, value)` native plugin pairs. [`encode`] writes them in the
    /// given order; the caller is responsible for sorting for deterministic
    /// output.
    pub native_plugins: Vec<(String, String)>,
}

// ---------------------------------------------------------------------------
// Serialise
// ---------------------------------------------------------------------------

/// Serialize `manifest` into the binary runtime manifest format.
pub fn encode(manifest: &RuntimeManifest) -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();

    buf.extend_from_slice(&MAGIC);
    write_u32(&mut buf, RUNTIME_MANIFEST_V1);

    write_str(&mut buf, &manifest.project_name);
    write_opt_str(&mut buf, manifest.startup_world.as_deref());
    write_opt_str(&mut buf, manifest.startup_node_bin.as_deref());
    write_str_vec(&mut buf, &manifest.engine_packages);
    write_str_vec(&mut buf, &manifest.project_settings);
    encode_graphics(&mut buf, &manifest.graphics);
    write_opt_f32(&mut buf, manifest.isometric_angle);
    write_opt_f32(&mut buf, manifest.y_sort_scale);
    write_u32(&mut buf, manifest.max_save_slots);
    write_str(&mut buf, &manifest.persistence_encryption);
    write_str(&mut buf, &manifest.persistence_integrity);
    write_opt_str(&mut buf, manifest.persistence_secret_key_env.as_deref());
    write_str_vec(&mut buf, &manifest.static_native_plugins);

    write_u16(&mut buf, manifest.native_plugins.len() as u16);
    for (key, value) in &manifest.native_plugins {
        write_str(&mut buf, key);
        write_str(&mut buf, value);
    }

    buf
}

fn encode_graphics(buf: &mut Vec<u8>, graphics: &GraphicsManifest) {
    write_str(buf, &graphics.backend);
    buf.push(graphics.device_preference.as_u8());
    buf.push(graphics.software_adapter.as_u8());
    write_opt_u32(buf, graphics.adapter_index);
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
    if version != RUNTIME_MANIFEST_V1 {
        return Err(AssetError::Deserialize(format!(
            "binary manifest: unsupported version {version}; expected v1"
        )));
    }

    let project_name = read_str(bytes, &mut pos)?.to_owned();
    let startup_world = read_opt_str(bytes, &mut pos)?;
    let startup_node_bin = read_opt_str(bytes, &mut pos)?;
    let engine_packages = read_str_vec(bytes, &mut pos)?;
    let project_settings = read_str_vec(bytes, &mut pos)?;
    let graphics = decode_graphics(bytes, &mut pos)?;
    let isometric_angle = read_opt_f32(bytes, &mut pos)?;
    let y_sort_scale = read_opt_f32(bytes, &mut pos)?;
    let max_save_slots = read_u32(bytes, &mut pos)?;
    let persistence_encryption = read_str(bytes, &mut pos)?.to_owned();
    let persistence_integrity = read_str(bytes, &mut pos)?.to_owned();
    let persistence_secret_key_env = read_opt_str(bytes, &mut pos)?;
    let static_native_plugins = read_str_vec(bytes, &mut pos)?;

    let plugin_count = read_u16(bytes, &mut pos)? as usize;
    let mut native_plugins = Vec::with_capacity(plugin_count);
    for _ in 0..plugin_count {
        let key = read_str(bytes, &mut pos)?.to_owned();
        let value = read_str(bytes, &mut pos)?.to_owned();
        native_plugins.push((key, value));
    }

    if pos != bytes.len() {
        return Err(AssetError::Deserialize(format!(
            "binary manifest: {} trailing bytes",
            bytes.len() - pos
        )));
    }

    Ok(RuntimeManifest {
        project_name,
        startup_world,
        startup_node_bin,
        engine_packages,
        project_settings,
        graphics,
        isometric_angle,
        y_sort_scale,
        max_save_slots,
        persistence_encryption,
        persistence_integrity,
        persistence_secret_key_env,
        static_native_plugins,
        native_plugins,
    })
}

fn decode_graphics(bytes: &[u8], pos: &mut usize) -> Result<GraphicsManifest, AssetError> {
    let backend = read_str(bytes, pos)?.to_owned();
    let device_preference = GraphicsPreference::from_u8(read_tag(bytes, pos)?)?;
    let software_adapter = SoftwareAdapterPolicy::from_u8(read_tag(bytes, pos)?)?;
    let adapter_index = read_opt_u32(bytes, pos)?;

    Ok(GraphicsManifest {
        backend,
        device_preference,
        software_adapter,
        adapter_index,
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
mod tests {
    use super::*;

    fn full_manifest() -> RuntimeManifest {
        RuntimeManifest {
            project_name: "Demo Project".to_string(),
            startup_world: Some("worlds/main.acacia".to_string()),
            startup_node_bin: Some("worlds/main.bin".to_string()),
            engine_packages: vec!["acacia-core".to_string(), "acacia-render".to_string()],
            project_settings: vec!["settings/project/rendering_2d.acaciadata".to_string()],
            graphics: GraphicsManifest {
                backend: "metal".to_string(),
                device_preference: GraphicsPreference::Performance,
                software_adapter: SoftwareAdapterPolicy::AllowFallback,
                adapter_index: Some(1),
            },
            isometric_angle: Some(30.0),
            y_sort_scale: Some(0.5),
            max_save_slots: 8,
            persistence_encryption: "aes-gcm".to_string(),
            persistence_integrity: "hmac".to_string(),
            persistence_secret_key_env: Some("ACACIA_SECRET".to_string()),
            static_native_plugins: vec!["physics".to_string()],
            native_plugins: vec![
                ("audio".to_string(), "plugins/audio.dylib".to_string()),
                ("net".to_string(), "plugins/net.dylib".to_string()),
            ],
        }
    }

    fn minimal_manifest() -> RuntimeManifest {
        RuntimeManifest {
            project_name: String::new(),
            startup_world: None,
            startup_node_bin: None,
            engine_packages: Vec::new(),
            project_settings: Vec::new(),
            graphics: GraphicsManifest {
                backend: "disabled".to_string(),
                device_preference: GraphicsPreference::Auto,
                software_adapter: SoftwareAdapterPolicy::Forbid,
                adapter_index: None,
            },
            isometric_angle: None,
            y_sort_scale: None,
            max_save_slots: 0,
            persistence_encryption: "none".to_string(),
            persistence_integrity: "none".to_string(),
            persistence_secret_key_env: None,
            static_native_plugins: Vec::new(),
            native_plugins: Vec::new(),
        }
    }

    #[test]
    fn full_round_trip() {
        let manifest = full_manifest();
        let bytes = encode(&manifest);
        let decoded = from_bytes(&bytes).expect("from_bytes failed");
        assert_eq!(decoded, manifest);
    }

    #[test]
    fn minimal_round_trip() {
        let manifest = minimal_manifest();
        let bytes = encode(&manifest);
        let decoded = from_bytes(&bytes).expect("from_bytes failed");
        assert_eq!(decoded, manifest);
    }

    #[test]
    fn require_and_efficiency_variants_round_trip() {
        let mut manifest = minimal_manifest();
        manifest.graphics.device_preference = GraphicsPreference::Efficiency;
        manifest.graphics.software_adapter = SoftwareAdapterPolicy::Require;
        let bytes = encode(&manifest);
        let decoded = from_bytes(&bytes).expect("from_bytes failed");
        assert_eq!(
            decoded.graphics.device_preference,
            GraphicsPreference::Efficiency
        );
        assert_eq!(
            decoded.graphics.software_adapter,
            SoftwareAdapterPolicy::Require
        );
    }

    #[test]
    fn wrong_magic_returns_error() {
        let mut bytes = encode(&minimal_manifest());
        bytes[0] = b'X';
        let err = from_bytes(&bytes).expect_err("wrong magic should fail");
        assert!(err.to_string().contains("magic"));
    }

    #[test]
    fn truncated_buffer_returns_error() {
        let bytes = encode(&full_manifest());
        let err = from_bytes(&bytes[..bytes.len() - 4]).expect_err("truncated buffer should fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn trailing_bytes_returns_error() {
        let mut bytes = encode(&minimal_manifest());
        bytes.push(0);
        let err = from_bytes(&bytes).expect_err("trailing bytes should fail");
        assert!(err.to_string().contains("trailing"));
    }

    #[test]
    fn unknown_enum_tag_returns_error() {
        // Hand-craft a buffer whose graphics preference tag is an invalid 9.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&MAGIC);
        write_u32(&mut bytes, RUNTIME_MANIFEST_V1);
        write_str(&mut bytes, "proj");
        write_opt_str(&mut bytes, None);
        write_opt_str(&mut bytes, None);
        write_str_vec(&mut bytes, &[]);
        write_str_vec(&mut bytes, &[]);
        // graphics section:
        write_str(&mut bytes, "disabled");
        bytes.push(9);
        bytes.push(0);
        write_opt_u32(&mut bytes, None);

        let err = from_bytes(&bytes).expect_err("unknown enum tag should fail");
        assert!(err.to_string().contains("graphics preference"));
    }
}
