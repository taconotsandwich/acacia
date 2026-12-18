use std::fs;
use std::path::Path;

use acacia_asset::RuntimeRole;
use tempfile::TempDir;

use super::super::clean::{CleanSelector, clean_products};
use crate::platform::{BuildProfile, TargetPlatform};

const PRODUCTS: [&str; 8] = [
    "builds/client/linux/dev",
    "builds/client/linux/release",
    "builds/client/web/dev",
    "builds/client/bare-pi/dev",
    "builds/server/linux/dev",
    "builds/tests/linux/dev",
    "caches/builds/client/linux/dev",
    "caches/builds/server/linux/dev",
];

const KEPT: [&str; 6] = [
    "builds/editor/debug",
    "caches/builds/native",
    "caches/builds/play",
    "caches/builds/tools/wasm-bindgen/1.0",
    "caches/imports/client",
    "imports/client",
];

fn project() -> TempDir {
    let project = TempDir::new().unwrap();
    for product in PRODUCTS.iter().chain(&KEPT) {
        let dir = project.path().join(product);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("file"), "x").unwrap();
    }
    project
}

fn present(project: &Path) -> Vec<&'static str> {
    PRODUCTS
        .iter()
        .chain(&KEPT)
        .copied()
        .filter(|product| project.join(product).exists())
        .collect()
}

fn missing_products(project: &Path) -> Vec<&'static str> {
    PRODUCTS
        .iter()
        .copied()
        .filter(|product| !project.join(product).exists())
        .collect()
}

#[test]
fn a_full_clean_removes_every_product_and_keeps_the_shared_caches() {
    let project = project();
    clean_products(project.path(), &CleanSelector::default()).unwrap();
    assert_eq!(present(project.path()), KEPT);
}

#[test]
fn a_full_clean_leaves_folders_it_does_not_own() {
    let project = project();
    let other = project.path().join("builds/qa");
    fs::create_dir_all(&other).unwrap();
    clean_products(project.path(), &CleanSelector::default()).unwrap();
    assert!(other.exists());
    assert!(project.path().join("builds/editor/debug").exists());
}

#[test]
fn a_role_clean_removes_that_role_and_its_caches_only() {
    let project = project();
    let selector = CleanSelector {
        role: Some(RuntimeRole::Server),
        ..CleanSelector::default()
    };
    let removed = clean_products(project.path(), &selector).unwrap();
    assert_eq!(removed.len(), 2);
    assert_eq!(
        missing_products(project.path()),
        ["builds/server/linux/dev", "caches/builds/server/linux/dev"]
    );
}

#[test]
fn a_profile_clean_removes_it_for_every_role_target_and_the_tests() {
    let project = project();
    let selector = CleanSelector {
        profile: Some(BuildProfile::Dev),
        ..CleanSelector::default()
    };
    clean_products(project.path(), &selector).unwrap();
    assert_eq!(
        present(project.path()),
        ["builds/client/linux/release"]
            .into_iter()
            .chain(KEPT)
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_target_clean_removes_that_target_only() {
    let project = project();
    let selector = CleanSelector {
        role: Some(RuntimeRole::Client),
        target: Some(TargetPlatform::Linux),
        profile: Some(BuildProfile::Release),
    };
    clean_products(project.path(), &selector).unwrap();
    assert_eq!(missing_products(project.path()), ["builds/client/linux/release"]);
}

#[test]
fn a_bare_target_clean_matches_every_host_profile_folder() {
    let project = project();
    fs::create_dir_all(project.path().join("builds/client/bare-other/dev")).unwrap();
    let selector = CleanSelector {
        target: Some(TargetPlatform::Bare),
        ..CleanSelector::default()
    };
    clean_products(project.path(), &selector).unwrap();
    assert!(!project.path().join("builds/client/bare-pi").join("dev").exists());
    assert!(!project.path().join("builds/client/bare-other/dev").exists());
    assert!(project.path().join("builds/client/linux/dev").exists());
}

#[test]
fn cleaning_a_project_without_builds_removes_nothing() {
    let project = TempDir::new().unwrap();
    assert!(
        clean_products(project.path(), &CleanSelector::default())
            .unwrap()
            .is_empty()
    );
    let selector = CleanSelector {
        role: Some(RuntimeRole::Client),
        ..CleanSelector::default()
    };
    assert!(clean_products(project.path(), &selector).unwrap().is_empty());
}
