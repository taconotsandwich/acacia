use alloc::vec;

use super::*;

fn renderer(byte: u8) -> AssetId {
    AssetId::from_uuid(uuid::Uuid::from_bytes([byte; 16]))
}

fn full_manifest() -> RuntimeManifest {
    RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: "Demo Project".to_string(),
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

/// The renderer section a version 0 manifest closes with: each renderer, then
/// one optional default per camera kind, Camera3D then Camera2D.
fn per_kind_defaults_section(
    renderers: &[BakedRenderer],
    camera3d: Option<AssetId>,
    camera2d: Option<AssetId>,
) -> Vec<u8> {
    let mut section = Vec::new();
    write_u16(&mut section, renderers.len() as u16);
    for renderer in renderers {
        section.extend_from_slice(renderer.id.value().as_bytes());
        write_u32(&mut section, renderer.pipeline.len() as u32);
        section.extend_from_slice(&renderer.pipeline);
    }
    for default in [camera3d, camera2d] {
        match default {
            Some(id) => {
                section.push(1);
                section.extend_from_slice(id.value().as_bytes());
            }
            None => section.push(0),
        }
    }
    section
}

/// `manifest` as a version 0 manifest wrote it, with `section` closing it.
fn per_kind_defaults_manifest(manifest: &RuntimeManifest, section: &[u8]) -> Vec<u8> {
    let mut stripped = manifest.clone();
    stripped.renderers = RendererManifest::default();
    let mut bytes = encode(&stripped).unwrap();
    // The empty renderer section is three empty counts.
    bytes.truncate(bytes.len() - 6);
    bytes[4..8].copy_from_slice(&PER_KIND_DEFAULTS_VERSION.to_le_bytes());
    bytes.extend_from_slice(section);
    bytes
}

#[test]
fn a_manifest_with_one_default_per_camera_kind_loads_into_the_defaults_list() {
    let manifest = full_manifest();
    let renderers = &manifest.renderers.renderers;
    for (camera3d, camera2d, defaults) in [
        (Some(renderer(1)), Some(renderer(2)), vec![renderer(1), renderer(2)]),
        (None, Some(renderer(2)), vec![renderer(2)]),
        (Some(renderer(1)), None, vec![renderer(1)]),
        (None, None, Vec::new()),
    ] {
        let bytes = per_kind_defaults_manifest(&manifest, &per_kind_defaults_section(renderers, camera3d, camera2d));

        let decoded = from_bytes(&bytes).expect("a version 0 manifest loads");

        assert_eq!(decoded.renderers.renderers, *renderers);
        assert_eq!(decoded.renderers.defaults, defaults);
        assert!(decoded.renderers.quality_levels.is_empty());
        assert_eq!(decoded.project_name, manifest.project_name);
        assert_eq!(decoded.native_plugins, manifest.native_plugins);
    }
}

#[test]
fn a_version_0_default_that_is_not_baked_returns_error() {
    let manifest = full_manifest();
    let section = per_kind_defaults_section(&manifest.renderers.renderers, None, Some(renderer(7)));

    let err = from_bytes(&per_kind_defaults_manifest(&manifest, &section)).expect_err("an unbaked default should fail");

    assert!(err.to_string().contains("is named but not baked"), "{err}");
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
}
