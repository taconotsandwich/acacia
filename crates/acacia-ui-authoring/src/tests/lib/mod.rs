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
