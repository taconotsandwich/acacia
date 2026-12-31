#[test]
fn checked_in_package_ffi_links_match_catalog() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let [live] = package_ffi_links::sync_reports(&workspace, false)
        .unwrap()
        .try_into()
        .unwrap();
    assert!(
        live.mismatches.is_empty() && !live.updated,
        "{} drifted from catalog; run `just packages sync --write`: {:?}",
        live.manifest.display(),
        live.mismatches
    );

    let root = std::env::temp_dir().join(format!("acacia-package-ffi-links-{}", std::process::id()));
    let path = root.join(package_ffi_links::PACKAGE_FFI_LINKS_PATH);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "pub fn register() {}\n").unwrap();
    let check = package_ffi_links::sync_reports(&root, false);
    let stale = std::fs::read_to_string(&path);
    let write = package_ffi_links::sync_reports(&root, true);
    let written = std::fs::read_to_string(&path);
    let recheck = package_ffi_links::sync_reports(&root, false);
    std::fs::remove_dir_all(&root).unwrap();

    let [check] = check.unwrap().try_into().unwrap();
    assert_eq!(check.mismatches.len(), 1, "a stale module is drift");
    assert!(!check.updated);
    assert_eq!(stale.unwrap(), "pub fn register() {}\n", "check mode leaves the module alone");
    let [write] = write.unwrap().try_into().unwrap();
    assert!(write.updated && write.mismatches.is_empty());
    assert_eq!(written.unwrap(), package_ffi_links::package_ffi_links_source());
    let [recheck] = recheck.unwrap().try_into().unwrap();
    assert!(recheck.mismatches.is_empty() && !recheck.updated);
}

#[test]
fn package_ffi_links_register_each_domain_once_under_its_package() {
    let source = package_ffi_links::package_ffi_links_source();
    let registrations = source
        .lines()
        .filter(|line| line.ends_with("::register();"))
        .collect::<Vec<_>>();
    let unique = registrations.iter().collect::<BTreeSet<_>>();
    assert_eq!(unique.len(), registrations.len(), "{registrations:#?}");
    assert_eq!(
        source
            .matches("    #[cfg(feature = \"acacia-http-server\")]\n    acacia_http_server_ffi::register();\n")
            .count(),
        1,
        "{source}"
    );
    assert_eq!(
        source.matches("    #[cfg(feature = \"acacia-networking\")]\n    acacia_net_ffi::register();\n").count(),
        1,
        "{source}"
    );
}

#[test]
fn shared_ffi_crate_emits_one_register_call_under_union_guard() {
    let source = package_ffi_links::package_ffi_links_source();
    assert_eq!(
        source.matches("acacia_animation_ffi::register();").count(),
        1,
        "shared animation FFI crate must register once:\n{source}"
    );
    assert_eq!(
        source
            .matches(
                "    #[cfg(any(feature = \"acacia-animation2d\", feature = \"acacia-animation3d\"))]\n    \
                 acacia_animation_ffi::register();\n"
            )
            .count(),
        1,
        "shared animation FFI crate must carry the union feature guard:\n{source}"
    );

    let base = package_spec("acacia-animation2d").expect("acacia-animation2d spec");
    let specs = [
        EnginePackageSpec {
            id: "acacia-alpha",
            crates: &["acacia-shared-ffi", "acacia-alpha-ffi"],
            runtime_features: &["acacia-alpha"],
            server_runtime_features: &[],
            ..*base
        },
        EnginePackageSpec {
            id: "acacia-beta",
            crates: &["acacia-shared-ffi", "acacia-beta-ffi"],
            runtime_features: &["acacia-beta"],
            server_runtime_features: &["internal-server-beta"],
            ..*base
        },
    ];
    let rendered = package_ffi_links::package_ffi_links_for(&specs);
    assert_eq!(
        rendered.matches("acacia_shared_ffi::register();").count(),
        1,
        "shared FFI crate must not duplicate register calls:\n{rendered}"
    );
    assert!(
        rendered.contains(
            "    #[cfg(any(feature = \"acacia-alpha\", feature = \"acacia-beta\", \
             feature = \"internal-server-beta\"))]\n    acacia_shared_ffi::register();\n"
        ),
        "shared FFI crate must union all owning runtime and server features:\n{rendered}"
    );
}

/// A managed script may ask for an asset type only once it is registered, so
/// a package without an `-ffi` crate has the runtime register its types.
#[test]
fn package_without_an_ffi_crate_registers_its_asset_types() {
    let source = package_ffi_links::package_ffi_links_source();
    assert_eq!(
        source
            .matches(
                "    #[cfg(feature = \"acacia-timeline\")]\n    {\n        struct Package;\n        \
                 acacia_scripting_core::requested_assets::register::<Package>(\
                 &[\"acacia.timeline.timeline\"]);\n    }\n"
            )
            .count(),
        1,
        "{source}"
    );
    assert_eq!(source.matches("struct Package;").count(), 1, "{source}");
}
