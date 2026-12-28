use alloc::{format, vec};

use acacia_core::{DevicePreference, SoftwareAdapterPolicy};

use super::*;
use crate::binary_manifest::{GraphicsManifest, RendererManifest};

fn encoded_image() -> Vec<u8> {
    let mut builder = ContentImageBuilder::new(vec![1, 2, 3]);
    builder
        .add_setting("settings/input.bin", vec![4, 5])
        .expect("setting should be accepted");
    builder
        .add_node("nodes/main.bin", vec![6, 7, 8])
        .expect("node should be accepted");
    builder.encode().expect("image should encode")
}

fn manifest() -> RuntimeManifest {
    RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: "Content Image Test".to_string(),
        save_name: "content-image-test".to_string(),
        startup_world: Some("worlds/main.acacia".to_string()),
        startup_node_bin: Some("nodes/main.bin".to_string()),
        engine_packages: vec!["acacia-core".to_string()],
        project_settings: vec!["settings/input.bin".to_string()],
        graphics: GraphicsManifest {
            device_preference: DevicePreference::Efficiency,
            software_adapter: SoftwareAdapterPolicy::Forbid,
        },
        max_save_slots: 3,
        persistence_encryption: "none".to_string(),
        persistence_integrity: "none".to_string(),
        persistence_secret_key_env: None,
        embedded_native_plugins: Vec::new(),
        native_plugins: Vec::new(),
        launch: Vec::new(),
        renderers: RendererManifest::default(),
    }
}

#[test]
fn round_trip_full_image() {
    let bytes = encoded_image();
    let image = ContentImage::from_bytes(&bytes).expect("image should decode");

    assert_eq!(image.runtime_bytes(), [1, 2, 3]);
    assert_eq!(
        image.settings().collect::<Vec<_>>(),
        vec![ImageEntry {
            path: "settings/input.bin",
            bytes: &[4, 5],
        }]
    );
    assert_eq!(
        image.nodes().collect::<Vec<_>>(),
        vec![ImageEntry {
            path: "nodes/main.bin",
            bytes: &[6, 7, 8],
        }]
    );
    assert_eq!(image.setting("settings/input.bin"), Some(&[4, 5][..]));
    assert_eq!(image.node("nodes/main.bin"), Some(&[6, 7, 8][..]));
    assert_eq!(image.setting("missing"), None);
}

#[test]
fn round_trip_empty_sections() {
    let bytes = ContentImageBuilder::new(Vec::new())
        .encode()
        .expect("image should encode");
    let image = ContentImage::from_bytes(&bytes).expect("image should decode");

    assert!(image.runtime_bytes().is_empty());
    assert_eq!(image.settings().count(), 0);
    assert_eq!(image.nodes().count(), 0);
}

#[test]
fn from_bytes_rejects_bad_magic() {
    let mut bytes = encoded_image();
    bytes[0] = b'X';

    assert_eq!(
        ContentImage::from_bytes(&bytes).expect_err("bad magic should fail"),
        ContentImageError::BadMagic
    );
}

#[test]
fn from_bytes_rejects_unsupported_version() {
    let mut bytes = encoded_image();
    let unsupported = CONTENT_IMAGE_VERSION + 1;
    bytes[4..8].copy_from_slice(&unsupported.to_le_bytes());

    let error = ContentImage::from_bytes(&bytes).expect_err("unknown version should fail");
    assert_eq!(error, ContentImageError::UnsupportedVersion(unsupported));
    assert_eq!(
        error.to_string(),
        format!("content image: unsupported version {unsupported}; expected {CONTENT_IMAGE_VERSION}")
    );
}

#[test]
fn from_bytes_rejects_truncated_blob() {
    let mut bytes = encoded_image();
    bytes.pop();

    assert!(matches!(
        ContentImage::from_bytes(&bytes),
        Err(ContentImageError::Malformed(_))
    ));
}

#[test]
fn from_bytes_rejects_trailing_bytes() {
    let mut bytes = encoded_image();
    bytes.push(0);

    let error = ContentImage::from_bytes(&bytes).expect_err("trailing byte should fail");
    assert!(matches!(error, ContentImageError::Malformed(_)));
    assert!(error.to_string().contains("trailing"));
}

#[test]
fn from_bytes_rejects_duplicate_paths() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&MAGIC);
    write_u32(&mut bytes, CONTENT_IMAGE_VERSION);
    write_u32(&mut bytes, 0);
    write_u32(&mut bytes, 2);
    for payload in [b"first".as_slice(), b"second".as_slice()] {
        write_str(&mut bytes, "settings/duplicate.bin").unwrap();
        write_u32(&mut bytes, payload.len() as u32);
        bytes.extend_from_slice(payload);
    }
    write_u32(&mut bytes, 0);

    assert_eq!(
        ContentImage::from_bytes(&bytes).expect_err("duplicate path should fail"),
        ContentImageError::DuplicateEntry("settings/duplicate.bin".to_string())
    );
}

#[test]
fn builder_rejects_duplicate_paths() {
    let mut builder = ContentImageBuilder::new(Vec::new());
    builder
        .add_node("nodes/duplicate.bin", vec![1])
        .expect("first node should be accepted");

    assert_eq!(
        builder
            .add_node("nodes/duplicate.bin", vec![2])
            .expect_err("duplicate node should fail"),
        ContentImageError::DuplicateEntry("nodes/duplicate.bin".to_string())
    );
}

#[test]
fn builder_rejects_long_paths() {
    let path = "x".repeat(u16::MAX as usize + 1);
    let mut builder = ContentImageBuilder::new(Vec::new());

    assert!(matches!(
        builder.add_setting(path, Vec::new()),
        Err(ContentImageError::Malformed(_))
    ));
}

#[test]
fn runtime_manifest_decodes_from_image() {
    let expected = manifest();
    let runtime = binary_manifest::encode(&expected).unwrap();
    let bytes = ContentImageBuilder::new(runtime).encode().expect("image should encode");
    let image = ContentImage::from_bytes(&bytes).expect("image should decode");

    assert_eq!(
        image.runtime_manifest().expect("runtime manifest should decode"),
        expected
    );
}

#[test]
fn lookups_borrow_from_the_image() {
    let bytes = encoded_image();
    let image = ContentImage::from_bytes(&bytes).expect("image should decode");
    let image_start = bytes.as_ptr() as usize;
    let image_end = image_start + bytes.len();

    let setting = image.setting("settings/input.bin").expect("setting should exist");
    let node = image.node("nodes/main.bin").expect("node should exist");
    let setting_path = image.settings().next().expect("setting should exist").path;
    let node_path = image.nodes().next().expect("node should exist").path;

    for borrowed in [setting, node, setting_path.as_bytes(), node_path.as_bytes()] {
        let start = borrowed.as_ptr() as usize;
        assert!(start >= image_start);
        assert!(start + borrowed.len() <= image_end);
    }
}
