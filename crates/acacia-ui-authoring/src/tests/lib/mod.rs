use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringFragment};

use super::{UiAuthoringContributor, UiAuthoringRegistry, selected_ui_authoring_fragments, ui_authoring_manifest};

#[test]
fn the_selected_packages_merge_into_one_manifest() {
    let manifest = ui_authoring_manifest().expect("the selected fragments merge");

    // The engine's own surface is always there, whatever the selection.
    assert!(manifest.entry(UiAuthoringEntryKind::Element, "div").is_some());
    assert!(manifest.entry(UiAuthoringEntryKind::Property, "color").is_some());
    for fragment in selected_ui_authoring_fragments() {
        assert!(
            manifest.package(fragment.owner()).is_some(),
            "{} contributed but is not in the manifest",
            fragment.owner()
        );
    }
}

struct SampleContributor {
    owner: &'static str,
    element: &'static str,
    schema_version: u32,
}

impl UiAuthoringContributor for SampleContributor {
    fn fragment(&self) -> UiAuthoringFragment {
        UiAuthoringFragment::new(DescriptorKey::new(self.owner).unwrap(), self.schema_version)
            .with_runtime_extension(DescriptorKey::new(format!("{}.ui", self.owner)).unwrap())
            .package_entry(
                UiAuthoringEntryKind::Element,
                self.element,
                &format!("package_{}", self.element),
            )
            .unwrap()
    }
}

#[test]
fn registry_merges_contributors_deterministically_and_deduplicates_identical_registrations() {
    let mut registry = UiAuthoringRegistry::new();
    registry.register(SampleContributor {
        owner: "acacia-zeta",
        element: "zeta-widget",
        schema_version: 1,
    });
    registry.register(SampleContributor {
        owner: "acacia-alpha",
        element: "alpha-widget",
        schema_version: 2,
    });
    registry.register(SampleContributor {
        owner: "acacia-alpha",
        element: "alpha-widget",
        schema_version: 2,
    });

    let fragments = registry.fragments();
    assert_eq!(fragments.len(), 2);
    assert_eq!(fragments[0].owner().as_str(), "acacia-alpha");
    assert_eq!(fragments[1].owner().as_str(), "acacia-zeta");

    let manifest = registry.manifest().expect("contributors merge cleanly");
    assert!(manifest.entry(UiAuthoringEntryKind::Element, "alpha-widget").is_some());
    assert!(manifest.entry(UiAuthoringEntryKind::Element, "zeta-widget").is_some());
}

#[test]
fn registry_rejects_conflicting_fragments_for_the_same_owner() {
    let mut registry = UiAuthoringRegistry::new();
    registry.register(SampleContributor {
        owner: "acacia-dup",
        element: "dup-a",
        schema_version: 1,
    });
    registry.register(SampleContributor {
        owner: "acacia-dup",
        element: "dup-b",
        schema_version: 2,
    });
    assert!(registry.manifest().is_err());
}
