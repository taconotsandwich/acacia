use acacia_api_desc::DescriptorKey;

use crate::authoring::{
    UiAuthoringEntryKind, UiAuthoringFragment, UiAuthoringMergeError, UiAuthoringObligation,
    merge_authoring_fragments,
};

fn key(text: &str) -> DescriptorKey {
    DescriptorKey::new(text).expect("descriptor key")
}

fn core_fragment() -> UiAuthoringFragment {
    UiAuthoringFragment::new(key("acacia-ui-core"), 1)
        .core_entry(UiAuthoringEntryKind::Element, "div", "ui_core_elements")
        .expect("div")
        .core_entry(UiAuthoringEntryKind::Element, "button", "ui_core_elements")
        .expect("button")
        .core_entry(UiAuthoringEntryKind::Attribute, "id", "ui_core_elements")
        .expect("id")
}

fn video_fragment() -> UiAuthoringFragment {
    UiAuthoringFragment::new(key("acacia-video"), 1)
        .with_runtime_extension(key("acacia-video.extension.video"))
        .package_entry(UiAuthoringEntryKind::Element, "video", "video_playback")
        .expect("video")
}

#[test]
fn the_merge_orders_entries_by_identity_whatever_order_fragments_arrive_in() {
    let forward = merge_authoring_fragments(&[core_fragment(), video_fragment()]).expect("merge");
    let reverse = merge_authoring_fragments(&[video_fragment(), core_fragment()]).expect("merge");

    assert_eq!(forward, reverse);
    assert_eq!(forward.digest(), reverse.digest());
    let ids: Vec<_> = forward.entries().iter().map(|entry| entry.id()).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    assert_eq!(ids, sorted);
    assert_eq!(forward.entries().len(), 4);
}

#[test]
fn an_entry_is_found_by_kind_and_name() {
    let manifest = merge_authoring_fragments(&[core_fragment(), video_fragment()]).expect("merge");

    let video = manifest
        .entry(UiAuthoringEntryKind::Element, "video")
        .expect("video element");
    assert_eq!(video.key().as_str(), "acacia-video.element.video");
    assert_eq!(
        video.obligation(),
        &UiAuthoringObligation::Package {
            owner: key("acacia-video"),
            suite: "video_playback".to_owned(),
        }
    );
    assert!(
        manifest
            .entry(UiAuthoringEntryKind::Attribute, "video")
            .is_none()
    );
    assert!(
        manifest
            .entry(UiAuthoringEntryKind::Element, "canvas")
            .is_none()
    );
}

#[test]
fn a_package_record_carries_the_extension_a_runtime_must_register() {
    let manifest = merge_authoring_fragments(&[core_fragment(), video_fragment()]).expect("merge");

    let video = manifest.package(&key("acacia-video")).expect("video owner");
    assert_eq!(video.schema_version(), 1);
    assert_eq!(
        video.runtime_extension().map(DescriptorKey::as_str),
        Some("acacia-video.extension.video")
    );
    let core = manifest
        .package(&key("acacia-ui-core"))
        .expect("core owner");
    assert_eq!(core.runtime_extension(), None);
}

#[test]
fn selecting_a_different_set_of_packages_changes_the_digest() {
    let with_video =
        merge_authoring_fragments(&[core_fragment(), video_fragment()]).expect("merge");
    let without_video = merge_authoring_fragments(&[core_fragment()]).expect("merge");

    assert_ne!(with_video.digest(), without_video.digest());
    assert_eq!(without_video.packages().len(), 1);
}

#[test]
fn bumping_a_schema_version_changes_the_digest() {
    let first = merge_authoring_fragments(&[video_fragment()]).expect("merge");
    let bumped = UiAuthoringFragment::new(key("acacia-video"), u32::MAX)
        .with_runtime_extension(key("acacia-video.extension.video"))
        .package_entry(UiAuthoringEntryKind::Element, "video", "video_playback")
        .expect("video");
    let second = merge_authoring_fragments(&[bumped]).expect("merge");

    assert_ne!(first.digest(), second.digest());
}

#[test]
fn declaring_the_same_entry_twice_is_rejected() {
    let duplicate = core_fragment()
        .core_entry(UiAuthoringEntryKind::Element, "div", "ui_core_elements")
        .expect("div again");

    assert_eq!(
        merge_authoring_fragments(&[duplicate]),
        Err(UiAuthoringMergeError::DuplicateKey {
            key: key("acacia-ui-core.element.div"),
        })
    );
}

#[test]
fn an_entry_covered_by_another_owner_is_rejected() {
    let poached = UiAuthoringFragment::new(key("acacia-video"), 1)
        .entry(
            UiAuthoringEntryKind::Element,
            "video",
            UiAuthoringObligation::Package {
                owner: key("acacia-ui-core"),
                suite: "ui_core_elements".to_owned(),
            },
        )
        .expect("video");

    assert_eq!(
        merge_authoring_fragments(&[poached]),
        Err(UiAuthoringMergeError::OwnerMismatch {
            key: key("acacia-video.element.video"),
            owner: key("acacia-video"),
        })
    );
}

#[test]
fn two_schema_versions_for_one_owner_are_rejected() {
    let older = UiAuthoringFragment::new(key("acacia-video"), 1);
    let newer = UiAuthoringFragment::new(key("acacia-video"), u32::MAX);

    assert_eq!(
        merge_authoring_fragments(&[older, newer]),
        Err(UiAuthoringMergeError::SchemaVersionConflict {
            owner: key("acacia-video"),
            first: 1,
            second: u32::MAX,
        })
    );
}

#[test]
fn an_entry_without_a_coverage_owner_is_rejected() {
    let uncovered = UiAuthoringFragment::new(key("acacia-ui-core"), 1)
        .core_entry(UiAuthoringEntryKind::Element, "div", "  ")
        .expect("div");

    assert_eq!(
        merge_authoring_fragments(&[uncovered]),
        Err(UiAuthoringMergeError::MissingCoverageOwner {
            key: key("acacia-ui-core.element.div"),
        })
    );
}

#[test]
fn the_description_names_every_owner_and_entry() {
    let manifest = merge_authoring_fragments(&[core_fragment(), video_fragment()]).expect("merge");
    let text = manifest.describe();

    assert_eq!(text.lines().count(), 6);
    assert!(text.contains("owner acacia-video schema=1 extension=acacia-video.extension.video\n"));
    assert!(text.contains("owner acacia-ui-core schema=1 extension=-\n"));
    assert!(text.contains(" element video acacia-video.element.video coverage=video_playback\n"));
}

#[test]
fn two_owners_claiming_the_same_element_are_rejected() {
    let rival = UiAuthoringFragment::new(key("acacia-rival"), 1)
        .package_entry(UiAuthoringEntryKind::Element, "video", "rival_playback")
        .expect("video");

    let error = merge_authoring_fragments(&[video_fragment(), rival]).expect_err("rival owner");
    let UiAuthoringMergeError::DuplicateSurface {
        first,
        second,
        kind,
        name,
    } = error
    else {
        panic!("expected a duplicate surface, got {error}");
    };
    assert_eq!(kind, UiAuthoringEntryKind::Element);
    assert_eq!(name, "video");
    let mut claimants = [first.as_str().to_owned(), second.as_str().to_owned()];
    claimants.sort();
    assert_eq!(
        claimants,
        ["acacia-rival.element.video", "acacia-video.element.video"]
    );
}

#[test]
fn one_name_may_be_both_an_element_and_an_attribute() {
    let fragment = UiAuthoringFragment::new(key("acacia-ui-core"), 1)
        .core_entry(UiAuthoringEntryKind::Element, "label", "ui_document_text")
        .expect("label element")
        .core_entry(UiAuthoringEntryKind::Attribute, "label", "ui_document_text")
        .expect("label attribute");

    let manifest = merge_authoring_fragments(&[fragment]).expect("merge");
    assert_eq!(manifest.entries().len(), 2);
}
