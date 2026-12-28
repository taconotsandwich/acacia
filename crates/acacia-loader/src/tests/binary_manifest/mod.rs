use alloc::vec;

use super::*;

fn renderer(byte: u8) -> AssetId {
    AssetId::from_uuid(uuid::Uuid::from_bytes([byte; 16]))
}

fn full_manifest() -> RuntimeManifest {
    RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: "Demo Project".to_string(),
        save_name: "demo-save".to_string(),
        startup_world: Some("worlds/main.acacia".to_string()),
        startup_node_bin: Some("worlds/main.bin".to_string()),
        engine_packages: vec!["acacia-core".to_string(), "acacia-rendering".to_string()],
        project_settings: vec!["settings/project/input.acaciadata".to_string()],
        graphics: GraphicsManifest {
            device_preference: DevicePreference::Performance,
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
        launch: vec![
            ("net.listen".to_string(), "quic://0.0.0.0:7777".to_string()),
            ("test.mode".to_string(), String::new()),
        ],
        renderers: RendererManifest {
            renderers: vec![
                BakedRenderer {
                    id: renderer(1),
                    pipeline: vec![1, 2, 3, 4, 250, 0, 128],
                },
                BakedRenderer {
                    id: renderer(2),
                    pipeline: vec![9],
                },
            ],
            defaults: vec![renderer(1), renderer(2)],
            quality_levels: vec![
                BakedQualityLevel::default(),
                BakedQualityLevel {
                    defaults: vec![renderer(2)],
                    substitutions: vec![(renderer(1), renderer(2))],
                },
            ],
        },
    }
}

fn minimal_manifest() -> RuntimeManifest {
    RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: String::new(),
        save_name: String::new(),
        startup_world: None,
        startup_node_bin: None,
        engine_packages: Vec::new(),
        project_settings: Vec::new(),
        graphics: GraphicsManifest {
            device_preference: DevicePreference::Auto,
            software_adapter: SoftwareAdapterPolicy::Forbid,
        },
        max_save_slots: 0,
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
fn full_round_trip() {
    let manifest = full_manifest();
    let bytes = encode(&manifest).unwrap();
    let decoded = from_bytes(&bytes).expect("from_bytes failed");
    assert_eq!(decoded, manifest);
}

#[test]
fn launch_values_round_trip_as_text_in_the_given_order() {
    let mut manifest = minimal_manifest();
    manifest.launch = [("test.mode", " a=b "), ("net.listen", ""), ("No Key", "\u{1f680}\n")]
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .to_vec();
    let decoded = from_bytes(&encode(&manifest).unwrap()).expect("from_bytes failed");
    assert_eq!(decoded, manifest);
}

/// The bytes of a manifest with one launch value, and where its key starts.
fn packed_launch_value() -> (Vec<u8>, usize) {
    let mut manifest = minimal_manifest();
    manifest.launch = vec![("net.listen".to_string(), "quic://a".to_string())];
    let bytes = encode(&manifest).unwrap();
    let key = bytes
        .windows(b"net.listen".len())
        .position(|window| window == b"net.listen")
        .unwrap();
    assert_eq!(
        bytes[key - 4..key],
        [1, 0, 10, 0],
        "the count and the length of the key"
    );
    (bytes, key)
}

#[test]
fn a_launch_table_cut_short_returns_error() {
    let (bytes, key) = packed_launch_value();
    let end = key + b"net.listen".len() + 2 + b"quic://a".len();
    assert_eq!(&bytes[end - 8..end], b"quic://a");
    for length in key - 4..end {
        let err = from_bytes(&bytes[..length]).expect_err("a cut launch table should fail");
        assert!(matches!(err, AssetError::Deserialize(_)), "{length}: {err:?}");
    }
}

#[test]
fn a_launch_count_or_length_past_the_end_returns_error() {
    let (bytes, key) = packed_launch_value();
    let value_length = key + b"net.listen".len();
    for prefix in [key - 4, key - 2, value_length] {
        let mut damaged = bytes.clone();
        damaged[prefix..prefix + 2].copy_from_slice(&u16::MAX.to_le_bytes());
        let err = from_bytes(&damaged).expect_err("a prefix past the end should fail");
        assert!(matches!(err, AssetError::Deserialize(_)), "{prefix}: {err:?}");
    }
}

#[test]
fn a_launch_value_that_is_not_utf8_returns_error() {
    let (bytes, key) = packed_launch_value();
    for at in [key, key + b"net.listen".len() + 2] {
        let mut damaged = bytes.clone();
        damaged[at] = 0xff;
        let err = from_bytes(&damaged).expect_err("bytes that are not text should fail");
        assert!(matches!(err, AssetError::Deserialize(_)), "{at}: {err:?}");
    }
}

#[test]
fn minimal_round_trip() {
    let mut manifest = minimal_manifest();
    manifest.engine_identity = EngineBuildIdentity::new("0.1.0".into(), "0".repeat(40), false).unwrap();
    manifest.max_save_slots = 10;
    let bytes = encode(&manifest).unwrap();
    #[cfg(feature = "std")]
    if std::env::var("ACACIA_UPDATE_SERIALIZATION_FIXTURES").as_deref() == Ok("1") {
        let fixture_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/serialization/runtime");
        std::fs::create_dir_all(&fixture_dir).unwrap();
        std::fs::write(fixture_dir.join("runtime.bin"), &bytes).unwrap();
        let catalog = crate::binary_catalog::BinaryCatalog::encode(&[], &[]).unwrap();
        std::fs::write(fixture_dir.join("catalog.bin"), catalog).unwrap();
    }
    let decoded = from_bytes(&bytes).expect("from_bytes failed");
    assert_eq!(decoded, manifest);
}

#[test]
fn engine_identity_round_trips_clean_and_dirty_builds() {
    for dirty in [false, true] {
        let mut manifest = minimal_manifest();
        manifest.engine_identity =
            EngineBuildIdentity::new("0.7.0".into(), "1234567890abcdef1234567890abcdef12345678".into(), dirty).unwrap();
        assert_eq!(
            from_bytes(&encode(&manifest).unwrap()).unwrap().engine_identity,
            manifest.engine_identity
        );
    }
}

#[test]
fn rejects_invalid_engine_identity_and_unstamped_manifest_format() {
    // The empty renderer section closes the manifest: the renderer, default
    // and quality level counts, after the engine dirty byte.
    let original = encode(&minimal_manifest()).unwrap();
    let mut invalid_commit = original.clone();
    let last_commit_byte = invalid_commit.len() - 8;
    invalid_commit[last_commit_byte] = b'!';
    assert!(
        from_bytes(&invalid_commit)
            .unwrap_err()
            .to_string()
            .contains("engine commit")
    );
    let mut invalid_dirty = original.clone();
    let dirty_byte = invalid_dirty.len() - 7;
    invalid_dirty[dirty_byte] = 2;
    assert!(
        from_bytes(&invalid_dirty)
            .unwrap_err()
            .to_string()
            .contains("engine dirty tag")
    );
}

#[test]
fn unsupported_manifest_version_is_a_typed_error() {
    let mut bytes = encode(&minimal_manifest()).unwrap();
    const UNSUPPORTED: u32 = RUNTIME_MANIFEST_VERSION + 1;
    bytes[4..8].copy_from_slice(&UNSUPPORTED.to_le_bytes());
    let err = from_bytes(&bytes).expect_err("an unsupported manifest version must not decode");
    assert!(
        matches!(
            err,
            AssetError::UnsupportedManifestVersion {
                found: UNSUPPORTED,
                expected: RUNTIME_MANIFEST_VERSION
            }
        ),
        "{err:?}"
    );
    assert_eq!(
        err.to_string(),
        format!(
            "runtime manifest: unsupported version {UNSUPPORTED}; expected {RUNTIME_MANIFEST_VERSION}; \
             rebuild the project with this engine"
        )
    );
}

#[test]
fn require_and_efficiency_variants_round_trip() {
    let mut manifest = minimal_manifest();
    manifest.graphics.device_preference = DevicePreference::Efficiency;
    manifest.graphics.software_adapter = SoftwareAdapterPolicy::Require;
    let bytes = encode(&manifest).unwrap();
    let decoded = from_bytes(&bytes).expect("from_bytes failed");
    assert_eq!(decoded.graphics.device_preference, DevicePreference::Efficiency);
    assert_eq!(decoded.graphics.software_adapter, SoftwareAdapterPolicy::Require);
}

#[test]
fn baked_renderers_are_found_by_id() {
    let decoded = from_bytes(&encode(&full_manifest()).unwrap()).expect("from_bytes failed");
    assert_eq!(decoded.renderers.pipeline(renderer(2)), Some(&[9u8][..]));
    assert_eq!(
        decoded.renderers.pipeline(renderer(1)),
        Some(&[1u8, 2, 3, 4, 250, 0, 128][..])
    );
    assert_eq!(decoded.renderers.pipeline(renderer(3)), None);
    assert_eq!(decoded.renderers.defaults, [renderer(1), renderer(2)]);
}

#[test]
fn default_renderer_that_is_not_baked_returns_error() {
    let mut manifest = minimal_manifest();
    manifest.renderers.defaults = vec![renderer(7)];
    let err = from_bytes(&encode(&manifest).unwrap()).expect_err("an unbaked default should fail");
    assert!(err.to_string().contains("renderer 07070707"), "{err}");
    assert!(err.to_string().contains("is named but not baked"), "{err}");
}

#[test]
fn a_quality_level_naming_a_renderer_that_is_not_baked_returns_error() {
    for level in [
        BakedQualityLevel {
            defaults: vec![renderer(7)],
            substitutions: Vec::new(),
        },
        BakedQualityLevel {
            defaults: Vec::new(),
            substitutions: vec![(renderer(1), renderer(7))],
        },
        BakedQualityLevel {
            defaults: Vec::new(),
            substitutions: vec![(renderer(7), renderer(1))],
        },
    ] {
        let mut manifest = full_manifest();
        manifest.renderers.quality_levels = vec![level];
        let err = from_bytes(&encode(&manifest).unwrap()).expect_err("an unbaked level renderer should fail");
        assert!(err.to_string().contains("is named but not baked"), "{err}");
    }
}

#[test]
fn truncated_renderer_pipeline_payload_returns_error() {
    let mut manifest = minimal_manifest();
    manifest.renderers.renderers.push(BakedRenderer {
        id: renderer(4),
        pipeline: vec![9, 9, 9, 9],
    });
    let mut bytes = encode(&manifest).unwrap();
    // Drop the default and quality level counts and two payload bytes, so the
    // declared length overruns the buffer.
    bytes.truncate(bytes.len() - 6);
    let err = from_bytes(&bytes).expect_err("truncated payload should fail");
    assert!(err.to_string().contains("renderer pipeline payload length"));
}

#[test]
fn wrong_magic_returns_error() {
    let mut bytes = encode(&minimal_manifest()).unwrap();
    bytes[0] = b'X';
    let err = from_bytes(&bytes).expect_err("wrong magic should fail");
    assert!(err.to_string().contains("magic"));
}

#[test]
fn truncated_buffer_returns_error() {
    let bytes = encode(&full_manifest()).unwrap();
    let err = from_bytes(&bytes[..bytes.len() - 4]).expect_err("truncated buffer should fail");
    assert!(matches!(err, AssetError::Deserialize(_)));
}

#[test]
fn trailing_bytes_returns_error() {
    let mut bytes = encode(&minimal_manifest()).unwrap();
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
    write_str(&mut bytes, "proj").unwrap();
    write_str(&mut bytes, "proj").unwrap();
    write_opt_str(&mut bytes, None).unwrap();
    write_opt_str(&mut bytes, None).unwrap();
    write_str_vec(&mut bytes, &[]).unwrap();
    write_str_vec(&mut bytes, &[]).unwrap();
    bytes.push(9);
    bytes.push(0);

    let err = from_bytes(&bytes).expect_err("unknown enum tag should fail");
    assert!(err.to_string().contains("graphics preference"));
}

#[test]
fn unknown_software_adapter_policy_tag_is_rejected() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&MAGIC);
    write_u32(&mut bytes, RUNTIME_MANIFEST_VERSION);
    write_str(&mut bytes, "proj").unwrap();
    write_str(&mut bytes, "proj").unwrap();
    write_opt_str(&mut bytes, None).unwrap();
    write_opt_str(&mut bytes, None).unwrap();
    write_str_vec(&mut bytes, &[]).unwrap();
    write_str_vec(&mut bytes, &[]).unwrap();
    bytes.push(device_preference_to_u8(DevicePreference::Auto));
    bytes.push(u8::MAX);

    let err = from_bytes(&bytes).expect_err("unknown software adapter policy tag should fail");
    assert!(err.to_string().contains("software adapter policy"));
}

#[test]
fn encode_rejects_strings_and_counts_past_their_prefix() {
    let mut manifest = minimal_manifest();
    manifest.project_name = "x".repeat(u16::MAX as usize + 1);
    let err = encode(&manifest).expect_err("an over-long project name must not truncate");
    assert!(matches!(err, BinaryError::Length { what: "string", .. }));

    let mut manifest = minimal_manifest();
    manifest.native_plugins = vec![(String::new(), String::new()); u16::MAX as usize + 1];
    let err = encode(&manifest).expect_err("the native plugin count must not wrap");
    assert!(matches!(
        err,
        BinaryError::Length {
            what: "native plugin count",
            ..
        }
    ));

    let mut manifest = minimal_manifest();
    manifest.launch = vec![(String::new(), String::new()); u16::MAX as usize + 1];
    let err = encode(&manifest).expect_err("the launch value count must not wrap");
    assert!(matches!(
        err,
        BinaryError::Length {
            what: "launch value count",
            ..
        }
    ));
}
