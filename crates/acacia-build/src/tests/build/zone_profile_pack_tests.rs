use acacia_core::Asset;

fn publish_typed_registry(project_root: &Path, entries: &[(AssetId, &str, &str, &str)]) {
    let mut registry_toml = format!("schema = {FIXTURE_REGISTRY_SCHEMA}\n\n");
    for (asset_id, path, type_name, importer_id) in entries {
        let registry_path = if path.starts_with("assets/") {
            (*path).to_owned()
        } else {
            format!("assets/{path}")
        };
        registry_toml.push_str(&format!(
            "[[assets]]\nid = \"{asset_id}\"\npath = \"{registry_path}\"\nkey = \"project://{registry_path}\"\n\
             type_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"{importer_id}\"\n\n\
             [assets.importer.settings]\n\n"
        ));
    }
    write_project_registry(project_root, &registry_toml);
}

fn publish_typed_asset(
    project_root: &Path,
    target: &acacia_asset::ImportTarget,
    asset_id: AssetId,
    path: &str,
    type_name: &str,
    bytes: &[u8],
) {
    publish_import_output(
        project_root,
        target,
        PublishedOutput {
            primary_asset_id: asset_id,
            asset_id,
            subasset: None,
            type_name,
            dependencies: &[],
            references: &[],
        },
        Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("asset.bin"),
        bytes,
    );
}

fn zone_profile_bytes(toml_source: &str) -> Vec<u8> {
    let value: acacia_binary::Value = toml::from_str(toml_source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

#[cfg(feature = "acacia-rendering")]
fn zone_test_schema(type_name: &str, asset_type: Option<&str>) -> acacia_core::SettingSchema {
    let mut fields = vec![acacia_core::SettingField::new(
        "density".into(),
        acacia_core::SettingValueKind::F32,
        acacia_core::SettingValue::F32(0.0),
        acacia_core::SettingBlend::Lerp,
        "Density".into(),
        String::new(),
        Some(acacia_core::SettingRange::new(Some(0.0), Some(10.0)).unwrap()),
        Vec::new(),
        None,
        None,
        Vec::new(),
    )
    .unwrap()];
    if let Some(asset_type) = asset_type {
        fields.push(
            acacia_core::SettingField::new(
                "lut".into(),
                acacia_core::SettingValueKind::AssetReference,
                acacia_core::SettingValue::AssetReference(AssetId::NIL),
                acacia_core::SettingBlend::Step,
                "LUT".into(),
                String::new(),
                None,
                Vec::new(),
                Some(asset_type.into()),
                None,
                Vec::new(),
            )
            .unwrap(),
        );
    }
    acacia_core::SettingSchema::new(type_name.into(), fields).unwrap()
}

#[cfg(feature = "acacia-rendering")]
fn encode_schema_declaration(
    owner: &str,
    schema: &acacia_core::SettingSchema,
) -> acacia_script_manifest::ZoneSchemaJson {
    let body = acacia_zone::__private::SchemaBody::new(schema, acacia_zone::ZoneResolveMode::Ordered);
    let value = acacia_binary::to_value(body).unwrap();
    acacia_script_manifest::ZoneSchemaJson {
        owner: owner.into(),
        schema: acacia_binary::binary_value::encode(&value).unwrap(),
    }
}

fn write_test_project_toml(project_root: &Path, packages: &[&str], labels_and_groups: &str) {
    let pkgs = packages
        .iter()
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project_root.join("zone-pack.acaprj"),
        format!(
            "[project]\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [{pkgs}]\n{labels_and_groups}\n"
        ),
    )
    .unwrap();
}

#[test]
fn pack_rejects_zone_profile_with_unknown_or_disabled_override_type() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path();
    write_test_project_toml(project_root, &[], "");
    std::fs::create_dir_all(project_root.join("assets")).unwrap();
    let target = test_target();
    ensure_import_target(project_root, &target);

    let profile_id = AssetId::new();
    let bytes = zone_profile_bytes(
        r#"
type = "acacia.zone.zoneprofile"
[[overrides]]
type_name = "acacia.post.Bloom"
fields = [{ name = "enabled", overrides = true, value = true }]
"#,
    );
    publish_typed_registry(
        project_root,
        &[(profile_id, "zones/bloom.zoneprofile", acacia_zone::ZoneProfile::TYPE_NAME, "zoneprofile")],
    );
    publish_typed_asset(
        project_root,
        &target,
        profile_id,
        "zones/bloom.zoneprofile",
        acacia_zone::ZoneProfile::TYPE_NAME,
        &bytes,
    );

    let ctx = BuildContext::new(
        project_root,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let err = step_pack_content_groups(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Zones(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ZoneBuildError::DecodeProfile { path, source }
                        if path == "assets/zones/bloom.zoneprofile"
                            && source.code == acacia_zone::ZoneErrorCode::UnavailableContent
                            && source.type_name.as_deref() == Some("acacia.post.Bloom")
                )
        ),
        "unexpected error: {err:?}"
    );
}

#[cfg(feature = "acacia-post")]
#[test]
fn pack_accepts_enabled_post_override_in_zone_profile() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path();
    write_test_project_toml(project_root, &["acacia-rendering", "acacia-post"], "");
    std::fs::create_dir_all(project_root.join("assets")).unwrap();
    let target = test_target();
    ensure_import_target(project_root, &target);

    let profile_id = AssetId::new();
    let bytes = zone_profile_bytes(
        r#"
type = "acacia.zone.zoneprofile"
[[overrides]]
type_name = "acacia.post.Bloom"
fields = [{ name = "enabled", overrides = true, value = true }]
"#,
    );
    publish_typed_registry(
        project_root,
        &[(profile_id, "zones/bloom.zoneprofile", acacia_zone::ZoneProfile::TYPE_NAME, "zoneprofile")],
    );
    publish_typed_asset(
        project_root,
        &target,
        profile_id,
        "zones/bloom.zoneprofile",
        acacia_zone::ZoneProfile::TYPE_NAME,
        &bytes,
    );

    let ctx = BuildContext::new(
        project_root,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_pack_content_groups(&ctx).unwrap();
}

#[cfg(feature = "acacia-rendering")]
#[test]
fn pack_validates_native_and_managed_zone_schemas_and_asset_references() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path();
    let tex_id = AssetId::new();
    let clip_id = AssetId::new();
    let profile_id = AssetId::new();
    let editor_tex_id = AssetId::new();
    write_test_project_toml(
        project_root,
        &["acacia-rendering"],
        &format!(
            "[assets.labels]\ntex = [\"{tex_id}\"]\nzones = [\"{profile_id}\"]\n\
             [assets.content_groups.textures]\nlabels = [\"tex\"]\ncompression = \"none\"\n\
             [assets.content_groups.zones]\nlabels = [\"zones\"]\ncompression = \"none\"\n"
        ),
    );
    std::fs::create_dir_all(project_root.join("assets")).unwrap();
    let target = test_target();
    ensure_import_target(project_root, &target);

    publish_typed_registry(
        project_root,
        &[
            (tex_id, "textures/lut.png", "acacia.image.texture", "image"),
            (clip_id, "audio/hit.wav", "acacia.audio.clip", "audio"),
            (editor_tex_id, "editor/debug.png", "acacia.image.texture", "image"),
            (profile_id, "zones/look.zoneprofile", acacia_zone::ZoneProfile::TYPE_NAME, "zoneprofile"),
        ],
    );
    publish_typed_asset(project_root, &target, tex_id, "textures/lut.png", "acacia.image.texture", b"png");
    publish_typed_asset(project_root, &target, clip_id, "audio/hit.wav", "acacia.audio.clip", b"wav");
    publish_typed_asset(project_root, &target, editor_tex_id, "editor/debug.png", "acacia.image.texture", b"ed");

    let managed_manifest = project_root.join("zone_schema_manifest.json");
    std::fs::write(
        &managed_manifest,
        serde_json::json!({
            "schemaVersion": acacia_scripting_core::zone_schema_records::MANAGED_ZONE_MANIFEST_SCHEMA,
            "schemas": [{
                "typeName": "game.cs.ZoneLook",
                "resolveMode": "Ordered",
                "fields": [
                    {
                        "name": "weight",
                        "valueKind": "F32",
                        "blend": "Lerp",
                        "label": "Weight",
                        "units": "",
                        "range": { "min": 1.0, "max": 5.0 },
                        "enumValues": [],
                        "assetType": null,
                        "nameScope": null
                    },
                    {
                        "name": "lut",
                        "valueKind": "AssetReference",
                        "blend": "Step",
                        "label": "LUT",
                        "units": "",
                        "range": null,
                        "enumValues": [],
                        "assetType": "acacia.image.texture",
                        "nameScope": null
                    }
                ]
            }]
        })
        .to_string(),
    )
    .unwrap();

    let native_schema = encode_schema_declaration("my-game-scripts", &zone_test_schema("game.rs.Fog", None));

    // Valid cross-group asset reference and valid native + managed schema fields pass.
    let valid_bytes = zone_profile_bytes(&format!(
        r#"
type = "acacia.zone.zoneprofile"
[[overrides]]
type_name = "game.rs.Fog"
fields = [{{ name = "density", overrides = true, value = 2.5 }}]
[[overrides]]
type_name = "game.cs.ZoneLook"
fields = [
    {{ name = "weight", overrides = true, value = 2.0 }},
    {{ name = "lut", overrides = true, value = "{tex_id}" }},
]
"#
    ));
    publish_typed_asset(
        project_root,
        &target,
        profile_id,
        "zones/look.zoneprofile",
        acacia_zone::ZoneProfile::TYPE_NAME,
        &valid_bytes,
    );

    let mut ctx = BuildContext::new(
        project_root,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    ctx.native_zone_schemas = vec![native_schema.clone()];
    ctx.managed_zone_schema_manifest = Some(managed_manifest.clone());
    step_pack_content_groups(&ctx).unwrap();

    // AssetId::NIL is allowed cleanly for AssetReference.
    let nil_bytes = zone_profile_bytes(
        r#"
type = "acacia.zone.zoneprofile"
[[overrides]]
type_name = "game.cs.ZoneLook"
fields = [{ name = "lut", overrides = true, value = "00000000-0000-0000-0000-000000000000" }]
"#,
    );
    publish_typed_asset(
        project_root,
        &target,
        profile_id,
        "zones/look.zoneprofile",
        acacia_zone::ZoneProfile::TYPE_NAME,
        &nil_bytes,
    );
    step_pack_content_groups(&ctx).unwrap();

    // Editor-only asset reference fails build.
    let editor_ref_bytes = zone_profile_bytes(&format!(
        r#"
type = "acacia.zone.zoneprofile"
[[overrides]]
type_name = "game.cs.ZoneLook"
fields = [{{ name = "lut", overrides = true, value = "{editor_tex_id}" }}]
"#
    ));
    publish_typed_asset(
        project_root,
        &target,
        profile_id,
        "zones/look.zoneprofile",
        acacia_zone::ZoneProfile::TYPE_NAME,
        &editor_ref_bytes,
    );
    let err = step_pack_content_groups(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Zones(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ZoneBuildError::UnpackedAssetReference {
                        path,
                        type_name,
                        field,
                        asset_id,
                    } if path == "assets/zones/look.zoneprofile"
                        && type_name == "game.cs.ZoneLook"
                        && field == "lut"
                        && *asset_id == editor_tex_id
                )
        ),
        "unexpected error: {err:?}"
    );

    // Wrong asset type fails build.
    let wrong_type_bytes = zone_profile_bytes(&format!(
        r#"
type = "acacia.zone.zoneprofile"
[[overrides]]
type_name = "game.cs.ZoneLook"
fields = [{{ name = "lut", overrides = true, value = "{clip_id}" }}]
"#
    ));
    publish_typed_asset(
        project_root,
        &target,
        profile_id,
        "zones/look.zoneprofile",
        acacia_zone::ZoneProfile::TYPE_NAME,
        &wrong_type_bytes,
    );
    let err = step_pack_content_groups(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Zones(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ZoneBuildError::AssetTypeMismatch {
                        expected,
                        actual,
                        asset_id,
                        ..
                    } if expected == "acacia.image.texture"
                        && actual == "acacia.audio.clip"
                        && *asset_id == clip_id
                )
        ),
        "unexpected error: {err:?}"
    );
}

#[cfg(feature = "acacia-audio")]
#[test]
fn pack_validates_audio_reverb_send_bus_names() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path();
    write_test_project_toml(project_root, &["acacia-audio"], "");
    std::fs::create_dir_all(project_root.join("assets")).unwrap();
    let settings_dir = project_root.join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    let target = test_target();
    ensure_import_target(project_root, &target);

    let profile_id = AssetId::new();
    publish_typed_registry(
        project_root,
        &[(
            profile_id,
            "zones/reverb.zoneprofile",
            acacia_zone::ZoneProfile::TYPE_NAME,
            "zoneprofile",
        )],
    );

    let publish_reverb = |bus: &str| {
        let bytes = zone_profile_bytes(&format!(
            r#"
type = "acacia.zone.zoneprofile"
[[overrides]]
type_name = "acacia.audio.ReverbSend"
fields = [
    {{ name = "bus", overrides = true, value = "{bus}" }},
    {{ name = "level", overrides = true, value = 1.5 }},
]
"#
        ));
        publish_typed_asset(
            project_root,
            &target,
            profile_id,
            "zones/reverb.zoneprofile",
            acacia_zone::ZoneProfile::TYPE_NAME,
            &bytes,
        );
    };

    let ctx = BuildContext::new(
        project_root,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();

    // Empty audio.bus is rejected at pack time.
    publish_reverb("");
    let err = step_pack_content_groups(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Zones(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ZoneBuildError::EmptyAudioBusName { type_name, field, .. }
                        if type_name == "acacia.audio.ReverbSend" && field == "bus"
                )
        ),
        "unexpected error: {err:?}"
    );

    // Without config/audio_mixer.acaciadata only "Master" exists.
    publish_reverb("MissingBus");
    let err = step_pack_content_groups(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Zones(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ZoneBuildError::UnknownAudioBus { bus, type_name, field, .. }
                        if bus == "MissingBus"
                            && type_name == "acacia.audio.ReverbSend"
                            && field == "bus"
                )
        ),
        "unexpected error: {err:?}"
    );

    publish_reverb("Master");
    step_pack_content_groups(&ctx).unwrap();

    // Custom bus declared in settings/project/audio_mixer.acaciadata succeeds, while an unlisted bus fails.
    std::fs::write(
        project_root.join(acacia_project::scaffold::PROJECT_AUDIO_MIXER_CONFIG),
        "type = \"acacia.audio.audiomixersettings\"\n\n[[buses]]\nname = \"HallVerb\"\nid = 1\n",
    )
    .unwrap();
    publish_reverb("MissingBus");
    let err = step_pack_content_groups(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Zones(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ZoneBuildError::UnknownAudioBus { bus, type_name, field, .. }
                        if bus == "MissingBus"
                            && type_name == "acacia.audio.ReverbSend"
                            && field == "bus"
                )
        ),
        "unexpected error: {err:?}"
    );

    publish_reverb("HallVerb");
    step_pack_content_groups(&ctx).unwrap();
}

#[test]
fn build_zone_registry_loads_default_managed_manifest_for_native_and_web() {
    for (target, subdir) in [
        (TargetPlatform::Linux, acacia_paths::SCRIPTS_NATIVE_SUBDIR),
        (TargetPlatform::Web, "scripts-web"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let project_root = dir.path();
        write_test_project_toml(project_root, &[], "");
        let ctx = BuildContext::new(project_root, BuildProfile::Dev, target, RuntimeRole::Client, None).unwrap();
        let manifest_path = ctx.paths.product_dir().join(subdir).join("zone_schema_manifest.json");
        std::fs::create_dir_all(manifest_path.parent().unwrap()).unwrap();
        std::fs::write(
            &manifest_path,
            serde_json::json!({
                "schemaVersion": acacia_scripting_core::zone_schema_records::MANAGED_ZONE_MANIFEST_SCHEMA,
                "schemas": [{
                    "typeName": "game.cs.DefaultManifestZone",
                    "resolveMode": "Ordered",
                    "fields": [{
                        "name": "intensity",
                        "valueKind": "F32",
                        "blend": "Lerp",
                        "label": "Intensity",
                        "units": "",
                        "range": null,
                        "enumValues": [],
                        "assetType": null,
                        "nameScope": null
                    }]
                }]
            })
            .to_string(),
        )
        .unwrap();

        let registry = super::zone_validation::build_zone_registry(&ctx).unwrap();
        assert!(
            acacia_zone::engine::zone_schemas(&registry)
                .iter()
                .any(|schema| schema.0.type_name == "game.cs.DefaultManifestZone"),
            "missing schema for {target:?}"
        );
    }
}

#[cfg(all(feature = "acacia-post", feature = "acacia-audio"))]
#[test]
fn build_zone_registry_registers_engine_schemas_only_for_packages_in_the_role_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path();
    write_test_project_toml(project_root, &["acacia-post", "acacia-audio"], "");
    let type_names = |ctx: &BuildContext| {
        acacia_zone::engine::zone_schemas(&super::zone_validation::build_zone_registry(ctx)
            .unwrap())
            .iter()
            .map(|schema| schema.0.type_name.clone())
            .collect::<Vec<_>>()
    };

    let client = BuildContext::new(
        project_root,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let client_types = type_names(&client);
    assert!(client_types.iter().any(|name| name == "acacia.post.Bloom"), "{client_types:?}");
    assert!(client_types.iter().any(|name| name == "acacia.audio.ReverbSend"), "{client_types:?}");

    let server = BuildContext::new(
        project_root,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Server,
        None,
    )
    .unwrap();
    assert_eq!(type_names(&server), Vec::<String>::new());
}
