use alloc::vec;

use super::*;

fn full_manifest() -> RuntimeManifest {
    RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: "Demo Project".to_string(),
        startup_world: Some("worlds/main.acacia".to_string()),
        startup_node_bin: Some("worlds/main.bin".to_string()),
        engine_packages: vec!["acacia-core".to_string(), "acacia-rendering".to_string()],
        project_settings: vec!["settings/project/input.acaciadata".to_string()],
        graphics: GraphicsManifest {
            device_preference: GraphicsPreference::Performance,
            software_adapter: SoftwareAdapterPolicy::Require,
        },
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
        engine_identity: acacia_engine_identity::compiled(),
        project_name: String::new(),
        startup_world: None,
        startup_node_bin: None,
        engine_packages: Vec::new(),
        project_settings: Vec::new(),
        graphics: GraphicsManifest {
            device_preference: GraphicsPreference::Auto,
            software_adapter: SoftwareAdapterPolicy::Forbid,
        },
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
fn engine_identity_round_trips_clean_and_dirty_builds() {
    for dirty in [false, true] {
        let mut manifest = minimal_manifest();
        manifest.engine_identity = EngineBuildIdentity::new(
            "0.7.0".into(),
            "1234567890abcdef1234567890abcdef12345678".into(),
            dirty,
        )
        .unwrap();
        assert_eq!(
            from_bytes(&encode(&manifest)).unwrap().engine_identity,
            manifest.engine_identity
        );
    }
}

#[test]
fn rejects_invalid_engine_identity_and_unstamped_manifest_format() {
    let original = encode(&minimal_manifest());
    let mut invalid_commit = original.clone();
    let last_commit_byte = invalid_commit.len() - 3;
    invalid_commit[last_commit_byte] = b'!';
    assert!(from_bytes(&invalid_commit)
        .unwrap_err()
        .to_string()
        .contains("engine commit"));
    let mut invalid_dirty = original.clone();
    let dirty_byte = invalid_dirty.len() - 2;
    invalid_dirty[dirty_byte] = 2;
    assert!(from_bytes(&invalid_dirty)
        .unwrap_err()
        .to_string()
        .contains("engine dirty tag"));
    let mut old_format = original;
    old_format[4..8].copy_from_slice(&3u32.to_le_bytes());
    assert!(from_bytes(&old_format)
        .unwrap_err()
        .to_string()
        .contains("unsupported version"));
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
