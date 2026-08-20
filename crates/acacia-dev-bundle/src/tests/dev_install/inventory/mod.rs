use std::{fs, path::Path};

use super::*;
use crate::dev_install::{activation::activate_bundle, slot_install::install_bundle_slot};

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
        install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot).unwrap();
    }
    activate_bundle(
        &layout,
        &BundleId::parse("zeta").unwrap(),
        InstallPlatform::Ubuntu,
    )
    .unwrap();

    let inventory = bundle_inventory(&layout).unwrap();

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
