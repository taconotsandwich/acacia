use std::{fs, path::Path};

use super::*;
use crate::dev_install::{
    activation::activate_bundle, slot_install::install_bundle_slot,
    slot_uninstall::uninstall_bundle_slot,
};

fn stage(root: &Path) -> std::path::PathBuf {
    let stage = root.join("stage");
    fs::create_dir_all(stage.join("bin")).unwrap();
    fs::write(stage.join("bin/acacia"), b"cli").unwrap();
    stage
}

#[cfg(unix)]
#[test]
fn inventory_is_sorted_and_marks_one_active_slot() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let source = stage(temp.path());
    for id in ["zeta", "alpha"] {
        let slot = layout.slot(&BundleId::parse(id).unwrap());
        install_bundle_slot(
            &source,
            "core",
            InstallPlatform::Ubuntu,
            &layout,
            &slot,
            |_| Ok(()),
        )
        .unwrap();
    }
    activate_bundle(
        &layout,
        &BundleId::parse("zeta").unwrap(),
        InstallPlatform::Ubuntu,
    )
    .unwrap();

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let inventory = bundle_inventory(&layout, &workspace).unwrap();

    assert_eq!(
        inventory
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "zeta"]
    );
    assert!(!inventory[0].active);
    assert!(inventory[1].active);
}

#[cfg(unix)]
#[test]
fn a_slot_whose_selector_names_an_unknown_feature_lists_as_outdated_and_uninstalls() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let source = stage(temp.path());
    let slots = [
        ("current", "core"),
        ("renamed", "acacia-retired"),
        ("listed", "acacia-input,acacia-retired"),
    ];
    for (id, selector) in slots {
        let slot = layout.slot(&BundleId::parse(id).unwrap());
        install_bundle_slot(
            &source,
            selector,
            InstallPlatform::Ubuntu,
            &layout,
            &slot,
            |_| Ok(()),
        )
        .unwrap();
    }
    let listed = BundleId::parse("listed").unwrap();
    activate_bundle(&layout, &listed, InstallPlatform::Ubuntu).unwrap();

    let inventory = bundle_inventory(&layout, &workspace).unwrap();
    assert_eq!(
        inventory
            .iter()
            .map(|entry| (entry.id.as_str(), entry.selector.as_str(), entry.outdated))
            .collect::<Vec<_>>(),
        [
            ("current", "core", false),
            ("listed", "acacia-input,acacia-retired", true),
            ("renamed", "acacia-retired", true),
        ]
    );

    for id in ["renamed", "listed"] {
        let slot = layout.slot(&BundleId::parse(id).unwrap());
        uninstall_bundle_slot(&layout, &slot.id).unwrap();
        assert!(!slot.slot_dir.exists());
    }
    assert!(fs::symlink_metadata(layout.bin_dir.join("acacia")).is_err());
    assert_eq!(bundle_inventory(&layout, &workspace).unwrap().len(), 1);
}
