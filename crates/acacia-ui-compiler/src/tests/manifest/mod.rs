use std::fs;
use std::path::PathBuf;

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringFragment, UiAuthoringMergeError};
use acacia_ui_core::authoring::CORE_AUTHORING_OWNER;
use acacia_ui_style::STYLE_AUTHORING_OWNER;

use super::{AUTHORING_MANIFEST_PATH, assemble_authoring_manifest};

fn package(owner: &str, element: &str) -> UiAuthoringFragment {
    let key = DescriptorKey::new(owner).expect("the owner key is valid");
    UiAuthoringFragment::new(key, 1)
        .package_entry(UiAuthoringEntryKind::Element, element, "package_suite")
        .expect("the element name is a descriptor name")
}

#[test]
fn the_engine_always_contributes_its_own_surface() {
    let manifest = assemble_authoring_manifest(&[]).expect("the engine's fragments merge");
    let owners: Vec<&str> = manifest
        .packages()
        .iter()
        .map(|package| package.owner().as_str())
        .collect();

    assert_eq!(owners, [CORE_AUTHORING_OWNER, STYLE_AUTHORING_OWNER]);
    assert!(
        manifest
            .entry(UiAuthoringEntryKind::Element, "div")
            .is_some()
    );
    assert!(
        manifest
            .entry(UiAuthoringEntryKind::Property, "color")
            .is_some()
    );
}

#[test]
fn a_selected_package_adds_its_entries_and_changes_the_digest() {
    let engine = assemble_authoring_manifest(&[]).expect("the engine's fragments merge");
    let with_video =
        assemble_authoring_manifest(&[package("acacia-video", "video")]).expect("video merges");

    assert!(
        engine
            .entry(UiAuthoringEntryKind::Element, "video")
            .is_none()
    );
    let entry = with_video
        .entry(UiAuthoringEntryKind::Element, "video")
        .expect("the package declares the element");
    assert_eq!(entry.key().as_str(), "acacia-video.element.video");
    assert_ne!(engine.digest(), with_video.digest());
}

#[test]
fn two_packages_cannot_claim_the_same_element() {
    let error = assemble_authoring_manifest(&[
        package("acacia-video", "video"),
        package("acacia-other", "video"),
    ])
    .expect_err("one element has one owner");

    assert!(matches!(
        error,
        UiAuthoringMergeError::DuplicateSurface {
            kind: UiAuthoringEntryKind::Element,
            ref name,
            ..
        } if name == "video"
    ));
}

#[test]
fn a_package_cannot_shadow_a_core_element() {
    let error = assemble_authoring_manifest(&[package("acacia-video", "div")])
        .expect_err("core owns <div>");

    assert!(matches!(
        error,
        UiAuthoringMergeError::DuplicateSurface { ref name, .. } if name == "div"
    ));
}

#[test]
fn the_committed_manifest_describes_the_engine_surface() {
    let manifest = assemble_authoring_manifest(&[]).expect("the engine's fragments merge");
    let described = manifest.describe();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(AUTHORING_MANIFEST_PATH);
    if std::env::var_os("UPDATE_UI_AUTHORING_MANIFEST").is_some() {
        fs::write(&path, &described).expect("the committed manifest is writable");
        return;
    }
    let committed = fs::read_to_string(&path).expect("the committed manifest is readable");
    if described == committed {
        return;
    }

    let described_lines: Vec<&str> = described.lines().collect();
    let committed_lines: Vec<&str> = committed.lines().collect();
    let first = described_lines
        .iter()
        .zip(committed_lines.iter())
        .position(|(left, right)| left != right)
        .unwrap_or(described_lines.len().min(committed_lines.len()));
    panic!(
        "{AUTHORING_MANIFEST_PATH} no longer describes the engine's authoring surface.\n\
         first difference at line {}:\n\
           assembled: {}\n\
           committed: {}\n\
         regenerate with: UPDATE_UI_AUTHORING_MANIFEST=1 cargo test -p acacia-ui-compiler",
        first + 1,
        described_lines.get(first).unwrap_or(&"<end of file>"),
        committed_lines.get(first).unwrap_or(&"<end of file>"),
    );
}
