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
