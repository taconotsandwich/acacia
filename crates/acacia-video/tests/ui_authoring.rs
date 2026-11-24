//! A UI authoring build that selects the video package compiles documents
//! against the `<video>` element.

use acacia_ui_api::UiAuthoringEntryKind;
use acacia_ui_authoring::ui_authoring_manifest;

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
