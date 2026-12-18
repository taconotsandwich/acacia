fn compression_project(
    profile: BuildProfile,
    default: &str,
    group: &str,
    unassigned: bool,
) -> (tempfile::TempDir, BuildContext) {
    let dir = tempfile::tempdir().unwrap();
    let assigned = AssetId::new();
    let remaining = AssetId::new();
    std::fs::write(
        dir.path().join("acacia.toml"),
        format!(
            r#"
[project]
name = "compression"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-rendering"]
[build.release]
pack_compression = "{default}"
[assets.labels]
selected = ["{assigned}"]
[assets.content_groups.selected]
labels = ["selected"]
compression = "{group}"
"#
        ),
    )
    .unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    let mut assets = vec![(assigned, "selected.png")];
    if unassigned {
        assets.push((remaining, "remaining.png"));
    }
    for (id, name) in &assets {
        write_import_output(dir.path(), &test_target(), *id, name, &[42; 512]);
    }
    write_project_registry(dir.path(), &write_registry_toml(&assets));
    let ctx = BuildContext::new(dir.path(), profile, TargetPlatform::Linux, RuntimeRole::Client, None).unwrap();
    (dir, ctx)
}

#[test]
fn packed_content_decoders_follow_defaults_and_group_overrides() {
    use BuildProfile::{Dev, Release};
    let cases: &[(BuildProfile, &str, &str, bool, &[&str])] = &[
        (Release, "lz4", "", true, &["content-lz4"]),
        (Release, "zstd", "", true, &["content-zstd"]),
        (Release, "none", "", true, &[]),
        (
            Release,
            "lz4",
            "zstd",
            true,
            &["content-lz4", "content-zstd"],
        ),
        (
            Release,
            "zstd",
            "lz4",
            true,
            &["content-lz4", "content-zstd"],
        ),
        (Release, "zstd", "lz4", false, &["content-lz4"]),
        (Release, "lz4", "zstd", false, &["content-zstd"]),
        (Release, "zstd", "none", false, &[]),
        (Release, "none", "zstd", true, &["content-zstd"]),
        (Dev, "zstd", "", true, &["content-lz4"]),
        (Dev, "none", "zstd", true, &["content-lz4", "content-zstd"]),
        (Dev, "zstd", "none", false, &[]),
    ];
    for &(profile, default, group, unassigned, expected) in cases {
        let (_dir, ctx) = compression_project(profile, default, group, unassigned);
        build_and_pack_content_groups(&ctx).unwrap();
        step_generate_catalog(&ctx).unwrap();
        assert_eq!(
            content_compression_cargo_features(&ctx).unwrap(),
            expected,
            "{profile:?}: default={default}, group={group}, unassigned={unassigned}"
        );
        let catalog = BinaryCatalog::from_bytes(
            &std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap(),
        )
        .unwrap();
        let provider = acacia_loader::LocalProvider::new(ctx.paths.product_dir().join("data"));
        for entry in catalog.all_entries() {
            let group = catalog.group_descriptor(entry.content_group).unwrap();
            let bytes = acacia_loader::AssetProvider::fetch(&provider, group, entry).unwrap();
            assert_eq!(bytes, vec![42; 512]);
        }
    }
}

#[test]
fn decoder_selection_requires_a_valid_packed_catalog() {
    let (_dir, ctx) = compression_project(BuildProfile::Release, "zstd", "", false);
    let catalog_path = ctx.paths.product_dir().join("data/catalog.bin");
    let error = content_compression_cargo_features(&ctx).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::ReadPackedCatalog { path, .. }
                        if *path == catalog_path
                )
        ),
        "unexpected error: {error:?}"
    );
    std::fs::create_dir_all(ctx.paths.product_dir().join("data")).unwrap();
    std::fs::write(&catalog_path, b"truncated").unwrap();
    let error = content_compression_cargo_features(&ctx).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::DecodePackedCatalog { path, .. }
                        if *path == catalog_path
                )
        ),
        "unexpected error: {error:?}"
    );
}
