use acacia_ui_api::UiAuthoringEntryKind;

use super::{selected_ui_authoring_fragments, ui_authoring_manifest};

#[test]
fn the_selected_packages_merge_into_one_manifest() {
    let manifest = ui_authoring_manifest().expect("the selected fragments merge");

    // The engine's own surface is always there, whatever the selection.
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
    for fragment in selected_ui_authoring_fragments() {
        assert!(
            manifest.package(fragment.owner()).is_some(),
            "{} contributed but is not in the manifest",
            fragment.owner()
        );
    }
}

#[cfg(feature = "acacia-video")]
#[test]
fn selecting_the_video_package_declares_its_element() {
    let manifest = ui_authoring_manifest().expect("the selected fragments merge");
    let entry = manifest
        .entry(UiAuthoringEntryKind::Element, "video")
        .expect("the video package declares <video>");

    assert_eq!(entry.key().as_str(), "acacia-video.element.video");
    let package = manifest
        .packages()
        .iter()
        .find(|package| package.owner().as_str() == acacia_video::VIDEO_AUTHORING_OWNER)
        .expect("the video package is recorded");
    assert_eq!(
        package.runtime_extension().map(|key| key.as_str()),
        Some(acacia_video::VIDEO_RUNTIME_EXTENSION)
    );
}
