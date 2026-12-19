// Video containers are already compressed, so a group that compresses puts
// them in a sibling that stores them. The policy is on
// `content_group_format::write_staged_group`.

/// Project with one texture and one video, both labeled into one group whose
/// compression is `setting`.
fn project_with_a_video(project_dir: &Path, setting: &str) -> (AssetId, AssetId) {
    let texture = AssetId::new();
    let video = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering", "acacia-video"]

[assets.labels]
level = ["{texture}", "{video}"]

[assets.content_groups.core]
labels = ["level"]
always_loaded = true
compression = "{setting}"
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    write_import_output(
        project_dir,
        &test_target(),
        texture,
        "wall.texture",
        b"texture-bytes",
    );
    write_import_output(
        project_dir,
        &test_target(),
        video,
        "intro.video",
        b"video-bytes",
    );
    let registry_toml = write_registry_toml(&[
        (texture, "textures/wall.png"),
        (video, "videos/intro.webm"),
    ]);
    write_project_registry(project_dir, &registry_toml);

    (texture, video)
}

/// A group file's bytes. Returned rather than decoded, because
/// `AssetGroup` borrows them and a helper cannot hand out both.
fn group_bytes(ctx: &BuildContext, file_name: &str) -> Vec<u8> {
    std::fs::read(ctx.paths.product_dir().join("data/groups").join(file_name))
        .unwrap_or_else(|error| panic!("{file_name} should exist: {error}"))
}

/// A compressed group ships its video in a stored sibling, and nothing else
/// moves. Compressing an AV1 container is a full pass over the payload for
/// close to nothing, paid again by the player on load.
#[test]
fn a_compressed_group_stores_its_video_in_a_sibling() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let (texture, video) = project_with_a_video(project_dir, "zstd");

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    build_and_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let core_bytes = group_bytes(&ctx, "core.group");
    let core = acacia_asset::AssetGroup::from_bytes(&core_bytes).unwrap();
    assert_eq!(
        core.compression(),
        PackCompression::Zstd
    );
    assert!(core.record(texture).is_some(), "the texture still compresses");
    assert!(
        core.record(video).is_none(),
        "the video is not in the compressed group"
    );

    let stored_bytes = group_bytes(&ctx, "core.stored.group");
    let stored = acacia_asset::AssetGroup::from_bytes(&stored_bytes).unwrap();
    assert_eq!(
        stored.compression(),
        PackCompression::None,
        "a stored sibling stores"
    );
    assert_eq!(stored.records().len(), 1);
    assert!(stored.record(video).is_some());
}

/// The split is invisible to everything that reads the catalog: the video is
/// in the catalog, under its own key and label, in a group the loader can
/// find on disk, and the sibling inherits `always_loaded` -- which is what the
/// residency policy reads to keep a group's assets from being evicted.
#[test]
fn a_stored_sibling_keeps_the_catalog_whole() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let (texture, video) = project_with_a_video(project_dir, "lz4");

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    build_and_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let catalog_bytes = std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap();
    let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("catalog should decode");

    let entry = catalog.resolve_id(video).expect("the video is cataloged");
    assert_eq!(
        entry.keys,
        vec!["project://assets/videos/intro.webm".to_string()],
        "the key a game loads by is unchanged"
    );
    assert_eq!(entry.labels, vec!["level".to_string()]);

    let group = catalog
        .group_descriptor(entry.content_group)
        .expect("the sibling has a descriptor");
    assert_eq!(group.compression, PackCompression::None);
    assert!(
        group.always_loaded,
        "the sibling inherits what the project said about the group"
    );
    assert!(
        ctx.paths.product_dir().join("data").join(&group.file).exists(),
        "the loader can fetch {}",
        group.file
    );

    let texture_entry = catalog.resolve_id(texture).expect("the texture is cataloged");
    assert_ne!(
        texture_entry.content_group, entry.content_group,
        "the two are in different groups, which is the whole of the change"
    );
}

/// A group the project already asked to store is left whole. There is nothing
/// to split out of it, and a sibling holding everything would be the same
/// group under a second name.
#[test]
fn an_uncompressed_group_grows_no_sibling() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let (texture, video) = project_with_a_video(project_dir, "none");

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    build_and_pack_content_groups(&ctx).unwrap();

    assert!(
        !ctx.paths.product_dir().join("data/groups/core.stored.group").exists(),
        "nothing to store separately"
    );
    let core_bytes = group_bytes(&ctx, "core.group");
    let core = acacia_asset::AssetGroup::from_bytes(&core_bytes).unwrap();
    assert!(core.record(texture).is_some());
    assert!(core.record(video).is_some());
}

/// The suffix is reserved, because a project group carrying it would write
/// over a sibling's file. Refused by name, which is the thing the author can
/// act on.
#[test]
fn a_group_named_for_a_sibling_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let texture = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering"]

[assets.labels]
level = ["{texture}"]

[assets.content_groups."core.stored"]
labels = ["level"]
"#,
        ),
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    write_import_output(
        project_dir,
        &test_target(),
        texture,
        "wall.texture",
        b"texture-bytes",
    );
    write_project_registry(
        project_dir,
        &write_registry_toml(&[(texture, "textures/wall.png")]),
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let error = build_and_pack_content_groups(&ctx).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::ReservedGroupSuffix { group, suffix }
                        if group == "core.stored" && *suffix == ".stored"
                )
        ),
        "expected ReservedGroupSuffix for core.stored, got: {error:?}"
    );
}
