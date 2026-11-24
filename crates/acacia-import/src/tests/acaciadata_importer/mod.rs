#[cfg(feature = "acacia-animation2d")]
use super::animation_clips::SpriteAnimationClipDocument;
#[cfg(feature = "acacia-animation3d")]
use super::animation_clips::quat_from_array;
use super::materials::{
    MATERIAL_INSTANCE_ACTION, MATERIAL_INSTANCE_TYPE_NAME, MATERIAL_SHADER_ACTION,
    MATERIAL_SHADER_TYPE_NAME,
};
#[cfg(feature = "acacia-tilemap3d")]
use super::tiledata3d::TILE_DATA_3D_TYPE_NAME;
use super::tilesets3d::{TILESET_3D_ACTION, TILESET_3D_TYPE_NAME};
use super::*;
use acacia_core::AssetId;
use std::fs;
use std::path::Path;

#[cfg(feature = "acacia-animation3d")]
mod authored_values;
#[cfg(feature = "acacia-animation3d")]
mod clip_compression;
#[cfg(feature = "acacia-animation3d")]
mod montage;
#[cfg(feature = "acacia-animation3d")]
mod motion_database;
#[cfg(feature = "acacia-animation3d")]
mod retarget;
mod shape_profile;
#[cfg(feature = "acacia-tilemap3d")]
mod tile_data3d;
mod timeline;

#[test]
fn importer_rejects_untyped_acaciadata() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("untyped.acaciadata");
    fs::write(&source, "value = 1\n").unwrap();
    let context = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let error = match AcaciaDataImporter::test_default().execute(&context, &mut ()) {
        Err(error) => error,
        Ok(_) => panic!("untyped .acaciadata must be rejected"),
    };

    assert!(
        error
            .to_string()
            .contains(".acaciadata envelope requires a nonempty top-level string `type`")
    );
}

#[test]
fn importer_requires_enabled_packages_for_specialized_clips() {
    let dir = tempfile::tempdir().unwrap();
    let importer = AcaciaDataImporter::test_with_packages(false, false, false, false, false);
    for (type_name, package) in [
        (
            "acacia.animation2d.spriteanimationclip",
            "acacia-animation2d",
        ),
        ("acacia.animation3d.animationclip3d", "acacia-animation3d"),
        ("acacia.light3d.reflectionprobedata", "acacia-rendering3d"),
        ("acacia.light3d.probevolumedata", "acacia-rendering3d"),
        ("acacia.light3d.lightmapdata", "acacia-rendering3d"),
    ] {
        let source = dir.path().join(format!("{type_name}.acaciadata"));
        fs::write(&source, format!("type = \"{type_name}\"\n")).unwrap();
        let context = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            source.to_string_lossy().to_string(),
            dir.path().join("cache").to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );

        let error = importer
            .execute(&context, &mut ())
            .expect_err("disabled clip packages must reject the import");
        assert!(error.to_string().contains(package), "{error}");
    }
}

#[test]
fn importer_keeps_generic_typed_data_available_without_optional_packages() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("material.acaciadata");
    let contents = "type = \"MaterialAsset\"\n";
    fs::write(&source, contents).unwrap();
    let context = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let result = AcaciaDataImporter::test_with_packages(false, false, false, false, false)
        .execute(&context, &mut ())
        .expect("generic typed data must not require an optional package");

    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "MaterialAsset");
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    assert_eq!(&bytes[..4], b"AVAL");
    let expected: acacia_binary::Value = toml::from_str(contents).unwrap();
    assert_eq!(
        acacia_binary::binary_value::decode(&bytes).unwrap(),
        expected
    );
}

#[test]
fn material_shader_import_resolves_and_bakes_asset_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let asset_root = dir.path().canonicalize().unwrap();
    let source = asset_root.join("material.acaciadata");
    let material_id = AssetId::new();
    let shader_id = AssetId::new();
    let texture_id = AssetId::new();
    let shader_reference = "project://assets/shaders/stylized.wgsl";
    let texture_reference = "project://assets/textures/default.png";
    fs::write(
        &source,
        format!(
            "type = \"{MATERIAL_SHADER_TYPE_NAME}\"\nschema = 1\nshader = \"{shader_reference}\"\n\
             \n[[properties]]\nkind = \"texture2d\"\nname = \"albedo\"\nsampler = \"main\"\n\
             default = \"{texture_reference}\"\n"
        ),
    )
    .unwrap();

    let material_key = acacia_asset::AssetKey::project("assets/material.acaciadata").unwrap();
    let shader_key = acacia_asset::AssetKey::parse(shader_reference).unwrap();
    let analyze = ImportAnalyzeRequest::new(
        material_id,
        material_key.clone(),
        source.to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        std::collections::BTreeMap::from([
            (material_key.clone(), material_id),
            (shader_key, shader_id),
            (
                acacia_asset::AssetKey::parse(texture_reference).unwrap(),
                texture_id,
            ),
        ]),
    )
    .unwrap();
    let importer = AcaciaDataImporter::test_default();
    let analysis = importer.analyze(&analyze).unwrap();

    assert_eq!(
        analysis
            .asset_dependencies()
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>(),
        std::collections::HashSet::from([shader_id, texture_id])
    );
    assert_eq!(
        analysis.resolved_asset_references().get(shader_reference),
        Some(&shader_id)
    );
    assert_eq!(
        analysis.resolved_asset_references().get(texture_reference),
        Some(&texture_id)
    );
    assert!(analysis.action_variant().contains(MATERIAL_SHADER_ACTION));

    let primary = acacia_asset::ImportPrimaryInput::new(
        material_id,
        material_key,
        acacia_asset::hash_file(&source).unwrap(),
    )
    .unwrap();
    let dependencies = [
        (shader_id, shader_reference),
        (texture_id, texture_reference),
    ]
    .into_iter()
    .map(|(id, reference)| {
        acacia_asset::ImportAssetDependency::new(id, None, vec![reference.to_string()]).unwrap()
    })
    .collect();
    let identity = acacia_asset::ImportActionIdentity::new(
        primary,
        Vec::new(),
        dependencies,
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        acacia_asset::ImporterActionIdentity::new(
            "acaciadata",
            ACACIADATA_IMPORTER_ALGORITHM,
            analysis.action_variant().to_string(),
            "acacia-import",
            "test-engine",
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    let execute = ImportExecuteRequest::new(
        identity,
        source.to_string_lossy().into_owned(),
        asset_root.join("cache").to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
    )
    .unwrap();
    let result = importer.execute(&execute, &mut ()).unwrap();

    assert_eq!(result.outputs[0].type_name, MATERIAL_SHADER_TYPE_NAME);
    assert_eq!(
        result.outputs[0]
            .dependencies
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>(),
        std::collections::HashSet::from([shader_id, texture_id])
    );
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let value = acacia_binary::binary_value::decode(&bytes).unwrap();
    assert_eq!(
        value.get("shader").and_then(acacia_binary::Value::as_str),
        Some(shader_id.to_string().as_str())
    );
    let property = &value["properties"][0];
    assert_eq!(
        property
            .get("default")
            .and_then(acacia_binary::Value::as_str),
        Some(texture_id.to_string().as_str())
    );
}

#[test]
fn material_instance_import_resolves_shader_and_texture_properties() {
    let dir = tempfile::tempdir().unwrap();
    let asset_root = dir.path().canonicalize().unwrap();
    let source = asset_root.join("instance.acaciadata");
    let instance_id = AssetId::new();
    let shader_id = AssetId::new();
    let texture_id = AssetId::new();
    let shader_reference = "project://assets/materials/stylized.acaciadata";
    let texture_reference = "project://assets/textures/albedo.png";
    fs::write(
        &source,
        format!(
            "type = \"{MATERIAL_INSTANCE_TYPE_NAME}\"\nschema = 1\nshader = \"{shader_reference}\"\n\
             \n[properties]\ntint = [1.0, 0.5, 0.25, 1.0]\nrim_width = 2\n\
             albedo_texture = \"{texture_reference}\"\n"
        ),
    )
    .unwrap();

    let instance_key = acacia_asset::AssetKey::project("assets/instance.acaciadata").unwrap();
    let analyze = ImportAnalyzeRequest::new(
        instance_id,
        instance_key.clone(),
        source.to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        std::collections::BTreeMap::from([
            (instance_key.clone(), instance_id),
            (
                acacia_asset::AssetKey::parse(shader_reference).unwrap(),
                shader_id,
            ),
            (
                acacia_asset::AssetKey::parse(texture_reference).unwrap(),
                texture_id,
            ),
        ]),
    )
    .unwrap();
    let importer = AcaciaDataImporter::test_default();
    let analysis = importer.analyze(&analyze).unwrap();

    assert_eq!(
        analysis
            .asset_dependencies()
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>(),
        std::collections::HashSet::from([shader_id, texture_id])
    );
    assert_eq!(
        analysis.resolved_asset_references().get(shader_reference),
        Some(&shader_id)
    );
    assert_eq!(
        analysis.resolved_asset_references().get(texture_reference),
        Some(&texture_id)
    );
    assert!(analysis.action_variant().contains(MATERIAL_INSTANCE_ACTION));

    let primary = acacia_asset::ImportPrimaryInput::new(
        instance_id,
        instance_key,
        acacia_asset::hash_file(&source).unwrap(),
    )
    .unwrap();
    let dependencies = [
        (shader_id, shader_reference),
        (texture_id, texture_reference),
    ]
    .into_iter()
    .map(|(id, reference)| {
        acacia_asset::ImportAssetDependency::new(id, None, vec![reference.to_string()]).unwrap()
    })
    .collect();
    let identity = acacia_asset::ImportActionIdentity::new(
        primary,
        Vec::new(),
        dependencies,
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        acacia_asset::ImporterActionIdentity::new(
            "acaciadata",
            ACACIADATA_IMPORTER_ALGORITHM,
            analysis.action_variant().to_string(),
            "acacia-import",
            "test-engine",
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    let execute = ImportExecuteRequest::new(
        identity,
        source.to_string_lossy().into_owned(),
        asset_root.join("cache").to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
    )
    .unwrap();
    let result = importer.execute(&execute, &mut ()).unwrap();
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let value = acacia_binary::binary_value::decode(&bytes).unwrap();
    let properties = value["properties"].as_table().unwrap();

    assert_eq!(result.outputs[0].type_name, MATERIAL_INSTANCE_TYPE_NAME);
    assert_eq!(
        value["shader"].as_str(),
        Some(shader_id.to_string().as_str())
    );
    assert_eq!(
        properties["albedo_texture"].as_str(),
        Some(texture_id.to_string().as_str())
    );
    assert_eq!(properties["rim_width"].as_integer(), Some(2));
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn sprite_animation_clip_document_requires_canonical_playback_fields() {
    let frame = "[[frames]]\nsprite = \"hero.png#sprite/idle\"\nduration = 0.1\n";
    let missing_repeat = format!(
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         direction = \"forward\"\n\
         {frame}"
    );
    let missing_direction = format!(
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         repeat_count = 0\n\
         {frame}"
    );
    let unknown_loop_mode = format!(
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\
         loop_mode = \"Loop\"\n\
         {frame}"
    );

    assert!(toml::from_str::<SpriteAnimationClipDocument>(&missing_repeat).is_err());
    assert!(toml::from_str::<SpriteAnimationClipDocument>(&missing_direction).is_err());
    assert!(toml::from_str::<SpriteAnimationClipDocument>(&unknown_loop_mode).is_err());
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn sprite_animation_clip_document_requires_exactly_one_duration_per_frame() {
    let missing_duration = "type = \"acacia.animation2d.spriteanimationclip\"\n\
                            schema = \"acacia.sprite_animation_clip\"\n\
                            repeat_count = 0\n\
                            direction = \"forward\"\n\
                            [[frames]]\n\
                            sprite = \"hero.png#sprite/idle\"\n";
    let uniform_duration_field = "type = \"acacia.animation2d.spriteanimationclip\"\n\
                                  schema = \"acacia.sprite_animation_clip\"\n\
                                  frame_duration = 0.1\n\
                                  repeat_count = 0\n\
                                  direction = \"forward\"\n\
                                  [[frames]]\n\
                                  sprite = \"hero.png#sprite/idle\"\n\
                                  duration = 0.1\n";

    assert!(toml::from_str::<SpriteAnimationClipDocument>(missing_duration).is_err());
    assert!(toml::from_str::<SpriteAnimationClipDocument>(uniform_duration_field).is_err());
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn sprite_animation_clip_importer_rejects_noncanonical_schema_identity() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("wrong-schema.acaciadata");
    fs::write(
        &source,
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"other.sprite_animation_clip\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\
         [[frames]]\n\
         sprite = \"hero.png#sprite/idle\"\n\
         duration = 0.1\n",
    )
    .unwrap();
    let context = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let error = AcaciaDataImporter::test_with_packages(true, false, false, false, false)
        .execute(&context, &mut ())
        .expect_err("noncanonical schema identity must be rejected");

    assert_eq!(error.import_field(), Some("schema"), "{error}");
    assert!(
        error
            .to_string()
            .contains("must be acacia.sprite_animation_clip"),
        "{error}"
    );
}

#[test]
#[cfg(not(feature = "acacia-graph"))]
fn graph_remains_reserved_when_package_support_is_not_compiled() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("graph.acaciadata");
    fs::write(&source, b"type = \"Graph\"\nschema = \"acacia.graph.v1\"\n").unwrap();
    let context = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let error = AcaciaDataImporter::test_default()
        .execute(&context, &mut ())
        .expect_err("Graph source must never copy through")
        .to_string();
    assert!(
        error.contains("requires engine package acacia-graph"),
        "{error}"
    );
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
}

mod tileset3d;

/// An analysis request for the source `name` holding `contents`, in a project
/// whose registry holds only that source.
fn analyze_source(dir: &Path, name: &str, contents: &str) -> ImportAnalyzeRequest {
    let root = dir.canonicalize().unwrap();
    let source = root.join(name);
    fs::write(&source, contents).unwrap();
    let id = AssetId::new();
    let key = acacia_asset::AssetKey::project(format!("assets/{name}")).unwrap();
    ImportAnalyzeRequest::new(
        id,
        key.clone(),
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        std::collections::BTreeMap::from([(key, id)]),
    )
    .unwrap()
}

#[test]
fn typed_importers_name_the_field_of_a_reference_to_no_asset() {
    let dir = tempfile::tempdir().unwrap();
    let request = analyze_source(
        dir.path(),
        "material.acaciadata",
        &format!(
            "type = \"{MATERIAL_SHADER_TYPE_NAME}\"\nschema = 1\n\
             shader = \"project://assets/missing.wgsl\"\n"
        ),
    );

    let error = AcaciaDataImporter::test_default()
        .analyze(&request)
        .unwrap_err();

    assert_eq!(error.import_field(), Some("shader"), "{error}");
    assert!(error.to_string().contains("names no asset"), "{error}");
}

#[test]
fn typed_importers_name_the_field_they_refuse() {
    let dir = tempfile::tempdir().unwrap();
    let importer = AcaciaDataImporter::test_default();
    for (contents, field) in [
        (
            format!("type = \"{MATERIAL_INSTANCE_TYPE_NAME}\"\nschema = 1\n"),
            "shader",
        ),
        (
            format!(
                "type = \"{MATERIAL_INSTANCE_TYPE_NAME}\"\nschema = 1\n\
                 shader = \"project://assets/stylized.acaciadata\"\n\
                 [properties]\nalbedo_texture = \"\"\n"
            ),
            "properties.albedo_texture",
        ),
        (
            format!(
                "type = \"{MATERIAL_SHADER_TYPE_NAME}\"\nschema = 1\n\
                 shader = \"project://assets/stylized.wgsl\"\n\
                 [[properties]]\nkind = \"texture2d\"\nname = \"albedo\"\ndefault = 3\n"
            ),
            "properties[0].default",
        ),
    ] {
        let request = analyze_source(dir.path(), "material.acaciadata", &contents);

        let error = importer.analyze(&request).unwrap_err();

        assert_eq!(error.import_field(), Some(field), "{error}");
    }
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn sprite_animation_clip_names_the_frame_whose_sprite_is_no_asset() {
    let dir = tempfile::tempdir().unwrap();
    let request = analyze_source(
        dir.path(),
        "clip.acaciadata",
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\
         [[frames]]\n\
         sprite = \"project://assets/hero.png\"\n\
         duration = 0.1\n",
    );

    let error = AcaciaDataImporter::test_with_packages(true, false, false, false, false)
        .analyze(&request)
        .unwrap_err();

    assert_eq!(error.import_field(), Some("frames[0].sprite"), "{error}");
}

#[cfg(feature = "acacia-audio")]
mod audio_children;
#[cfg(feature = "acacia-audio")]
#[path = "audio.rs"]
mod audio_documents;
#[cfg(feature = "acacia-audio")]
mod audio_nesting;
#[cfg(feature = "acacia-audio")]
mod audio_project;
#[cfg(feature = "acacia-audio")]
mod audio_refusal_parity;
#[cfg(feature = "acacia-audio")]
mod audio_targets;
