use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringObligation};

use super::{VIDEO_AUTHORING_OWNER, VIDEO_RUNTIME_EXTENSION, video_authoring_fragment};

#[test]
fn the_package_declares_the_video_element_and_its_attributes() {
    let fragment = video_authoring_fragment();
    let elements: Vec<&str> = fragment
        .entries()
        .iter()
        .filter(|entry| entry.kind() == UiAuthoringEntryKind::Element)
        .map(|entry| entry.name())
        .collect();
    let attributes: Vec<&str> = fragment
        .entries()
        .iter()
        .filter(|entry| entry.kind() == UiAuthoringEntryKind::Attribute)
        .map(|entry| entry.name())
        .collect();

    assert_eq!(elements, ["video"]);
    assert_eq!(
        attributes,
        [
            "autoplay",
            "loop",
            "playback-speed",
            "poster",
            "error-poster",
            "poster-when-stopped",
            "object-fit",
            "object-position"
        ]
    );
    assert_eq!(fragment.owner().as_str(), VIDEO_AUTHORING_OWNER);
}

#[test]
fn every_entry_is_owned_by_the_package_and_needs_its_extension() {
    let fragment = video_authoring_fragment();

    assert_eq!(
        fragment.runtime_extension().map(|key| key.as_str()),
        Some(VIDEO_RUNTIME_EXTENSION),
        "a mounted document needs the package's extension registered"
    );
    for entry in fragment.entries() {
        let UiAuthoringObligation::Package { owner, .. } = entry.obligation() else {
            panic!("{} is engine-owned, not package-owned", entry.key());
        };
        assert_eq!(owner.as_str(), VIDEO_AUTHORING_OWNER);
        assert!(entry.key().as_str().starts_with("acacia-video."));
    }
}
