//! Hand-rolled binary codec for the runtime manifest (`data/runtime.bin`).
//!
//! Mirrors [`crate::binary_catalog`]: a `MAGIC` tag, a `u32` version, then every
//! field written in declared order with the little-endian, length-prefixed,
//! bounds-checked primitives from [`acacia_binary::binary_io`]. Parsing rejects a bad
//! magic, an unknown version, unknown enum tags, and any trailing bytes.

use crate::error::AssetError;
use acacia_binary::binary_io::{
    read_opt_f32, read_opt_str, read_str, read_str_vec, read_u16, read_u32,
};
#[cfg(any(feature = "authoring", test))]
use acacia_binary::binary_io::{
    write_opt_f32, write_opt_str, write_str, write_str_vec, write_u16, write_u32,
};

// ---------------------------------------------------------------------------
// Binary format constants
// ---------------------------------------------------------------------------

const MAGIC: [u8; 4] = *b"ARUN";
// v2 appends the optional build-time-compiled renderer pipeline payload.
const RUNTIME_MANIFEST_VERSION: u32 = 2;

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
            SoftwareAdapterPolicy::Require => 2,
        }
    }

    fn from_u8(value: u8) -> Result<Self, AssetError> {
        match value {
            0 => Ok(SoftwareAdapterPolicy::Forbid),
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
    pub device_preference: GraphicsPreference,
    pub software_adapter: SoftwareAdapterPolicy,
}

/// Baked runtime manifest stored at `data/runtime.bin`.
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
    pub embedded_native_plugins: Vec<String>,
    /// Sorted `(key, value)` native plugin pairs. The authoring encoder writes
    /// them in the given order, so its caller owns deterministic sorting.
    pub native_plugins: Vec<(String, String)>,
    /// The project's selected camera renderer, compiled to a binary
    /// `acacia_render::PipelineConfig` payload at build time. `None` when the
    /// project configures no renderer, in which case the runtime keeps the
    /// plugin-assembled default pipeline. The runtime decodes and merges this
    /// at boot; there is no C#-at-boot renderer resolution.
    pub renderer_pipeline: Option<Vec<u8>>,
}

// ---------------------------------------------------------------------------
// Serialise
// ---------------------------------------------------------------------------

/// Serialize `manifest` into the binary runtime manifest format.
#[cfg(any(feature = "authoring", test))]
pub fn encode(manifest: &RuntimeManifest) -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();

    buf.extend_from_slice(&MAGIC);
    write_u32(&mut buf, RUNTIME_MANIFEST_VERSION);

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
    write_str_vec(&mut buf, &manifest.embedded_native_plugins);

    write_u16(&mut buf, manifest.native_plugins.len() as u16);
    for (key, value) in &manifest.native_plugins {
        write_str(&mut buf, key);
        write_str(&mut buf, value);
    }

    write_opt_bytes(&mut buf, manifest.renderer_pipeline.as_deref());

    buf
}

/// Write an optional length-prefixed byte blob: a presence bool, then a `u32`
/// length and the raw bytes when present. Mirrors [`write_opt_str`] for `[u8]`.
#[cfg(any(feature = "authoring", test))]
fn write_opt_bytes(buf: &mut Vec<u8>, value: Option<&[u8]>) {
    match value {
        Some(bytes) => {
            buf.push(1);
            write_u32(buf, bytes.len() as u32);
            buf.extend_from_slice(bytes);
        }
        None => buf.push(0),
    }
}

/// Read the optional payload written by [`write_opt_bytes`], bounds-checked.
fn read_opt_bytes(bytes: &[u8], pos: &mut usize) -> Result<Option<Vec<u8>>, AssetError> {
    match read_tag(bytes, pos)? {
        0 => Ok(None),
        1 => {
            let len = read_u32(bytes, pos)? as usize;
            let end = pos.checked_add(len).filter(|end| *end <= bytes.len());
            let Some(end) = end else {
                return Err(AssetError::Deserialize(
                    "binary manifest: renderer pipeline payload length exceeds buffer".to_string(),
                ));
            };
            let payload = bytes[*pos..end].to_vec();
            *pos = end;
            Ok(Some(payload))
        }
        tag => Err(AssetError::Deserialize(format!(
            "binary manifest: invalid renderer pipeline presence tag {tag}"
        ))),
    }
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
        return Err(AssetError::Deserialize(format!(
            "binary manifest: unsupported version {version}; expected {RUNTIME_MANIFEST_VERSION}"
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
    let embedded_native_plugins = read_str_vec(bytes, &mut pos)?;

    let plugin_count = read_u16(bytes, &mut pos)? as usize;
    let mut native_plugins = Vec::with_capacity(plugin_count);
    for _ in 0..plugin_count {
        let key = read_str(bytes, &mut pos)?.to_owned();
        let value = read_str(bytes, &mut pos)?.to_owned();
        native_plugins.push((key, value));
    }

    let renderer_pipeline = read_opt_bytes(bytes, &mut pos)?;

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
        embedded_native_plugins,
        native_plugins,
        renderer_pipeline,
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
mod tests {
    use super::*;

    fn full_manifest() -> RuntimeManifest {
        RuntimeManifest {
            project_name: "Demo Project".to_string(),
            startup_world: Some("worlds/main.acacia".to_string()),
            startup_node_bin: Some("worlds/main.bin".to_string()),
            engine_packages: vec!["acacia-core".to_string(), "acacia-rendering".to_string()],
            project_settings: vec!["settings/project/rendering_2d.acaciadata".to_string()],
            graphics: GraphicsManifest {
                device_preference: GraphicsPreference::Performance,
                software_adapter: SoftwareAdapterPolicy::Require,
            },
            isometric_angle: Some(30.0),
            y_sort_scale: Some(0.5),
            max_save_slots: 8,
            persistence_encryption: "aes-gcm".to_string(),
            persistence_integrity: "hmac".to_string(),
            persistence_secret_key_env: Some("ACACIA_SECRET".to_string()),
            embedded_native_plugins: vec!["physics".to_string()],
            native_plugins: vec![
                ("audio".to_string(), "plugins/audio.dylib".to_string()),
                ("net".to_string(), "plugins/net.dylib".to_string()),
            ],
            renderer_pipeline: Some(vec![1, 2, 3, 4, 250, 0, 128]),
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
                device_preference: GraphicsPreference::Auto,
                software_adapter: SoftwareAdapterPolicy::Forbid,
            },
            isometric_angle: None,
            y_sort_scale: None,
            max_save_slots: 0,
            persistence_encryption: "none".to_string(),
            persistence_integrity: "none".to_string(),
            persistence_secret_key_env: None,
            embedded_native_plugins: Vec::new(),
            native_plugins: Vec::new(),
            renderer_pipeline: None,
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
    fn renderer_pipeline_payload_round_trips() {
        let mut manifest = minimal_manifest();
        manifest.renderer_pipeline = Some(vec![0, 255, 42, 7]);
        let decoded = from_bytes(&encode(&manifest)).expect("from_bytes failed");
        assert_eq!(decoded.renderer_pipeline, Some(vec![0, 255, 42, 7]));
    }

    #[test]
    fn truncated_renderer_pipeline_payload_returns_error() {
        let mut manifest = minimal_manifest();
        manifest.renderer_pipeline = Some(vec![9, 9, 9, 9]);
        let mut bytes = encode(&manifest);
        // Drop two payload bytes so the declared length overruns the buffer.
        bytes.truncate(bytes.len() - 2);
        let err = from_bytes(&bytes).expect_err("truncated payload should fail");
        assert!(err.to_string().contains("renderer pipeline payload length"));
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
        write_u32(&mut bytes, RUNTIME_MANIFEST_VERSION);
        write_str(&mut bytes, "proj");
        write_opt_str(&mut bytes, None);
        write_opt_str(&mut bytes, None);
        write_str_vec(&mut bytes, &[]);
        write_str_vec(&mut bytes, &[]);
        bytes.push(9);
        bytes.push(0);

        let err = from_bytes(&bytes).expect_err("unknown enum tag should fail");
        assert!(err.to_string().contains("graphics preference"));
    }

    #[test]
    fn removed_software_fallback_tag_is_rejected() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&MAGIC);
        write_u32(&mut bytes, RUNTIME_MANIFEST_VERSION);
        write_str(&mut bytes, "proj");
        write_opt_str(&mut bytes, None);
        write_opt_str(&mut bytes, None);
        write_str_vec(&mut bytes, &[]);
        write_str_vec(&mut bytes, &[]);
        bytes.push(GraphicsPreference::Auto.as_u8());
        bytes.push(1);

        let err = from_bytes(&bytes).expect_err("removed fallback tag should fail");
        assert!(err.to_string().contains("software adapter policy"));
    }
}
