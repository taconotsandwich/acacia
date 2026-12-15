use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UIAuthoringEntryKind, UIAuthoringFragment};

use super::{
    UIAuthoringContributor, UIAuthoringRegistry, register_ui_authoring_contributor, register_ui_authoring_fragment,
    selected_ui_authoring_fragments, ui_authoring_manifest,
};

fn owners(fragments: &[UIAuthoringFragment]) -> Vec<&str> {
    fragments.iter().map(|fragment| fragment.owner().as_str()).collect()
}

fn global_function_fragment() -> UIAuthoringFragment {
    SampleContributor {
        owner: "acacia-global-function",
        element: "global-function-widget",
        schema_version: 1,
    }
    .fragment()
}

/// The only test that touches the process-wide registry, so no other test
/// sees what it registers part way through.
#[test]
fn the_selected_packages_merge_into_one_manifest() {
    register_ui_authoring_fragment(global_function_fragment);
    register_ui_authoring_contributor(SampleContributor {
        owner: "acacia-global-contributor",
        element: "global-contributor-widget",
        schema_version: 1,
    });

    let manifest = ui_authoring_manifest().expect("the selected fragments merge");

    // The engine's own surface is always there, whatever the selection.
    assert!(manifest.entry(UIAuthoringEntryKind::Element, "div").is_some());
    assert!(manifest.entry(UIAuthoringEntryKind::Property, "color").is_some());
    assert!(
        manifest
            .entry(UIAuthoringEntryKind::Element, "global-function-widget")
            .is_some()
    );
    assert!(
        manifest
            .entry(UIAuthoringEntryKind::Element, "global-contributor-widget")
            .is_some()
    );
    let selected = selected_ui_authoring_fragments();
    let selected_owners = owners(&selected);
    assert!(
        selected_owners.contains(&"acacia-global-function"),
        "{selected_owners:?}"
    );
    assert!(
        selected_owners.contains(&"acacia-global-contributor"),
        "{selected_owners:?}"
    );
    for fragment in &selected {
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

impl UIAuthoringContributor for SampleContributor {
    fn fragment(&self) -> UIAuthoringFragment {
        UIAuthoringFragment::new(DescriptorKey::new(self.owner).unwrap(), self.schema_version)
            .with_runtime_extension(DescriptorKey::new(format!("{}.ui", self.owner)).unwrap())
            .package_entry(
                UIAuthoringEntryKind::Element,
                self.element,
                &format!("package_{}", self.element),
            )
            .unwrap()
    }
}

#[test]
fn registry_merges_contributors_deterministically_and_deduplicates_identical_registrations() {
    let mut registry = UIAuthoringRegistry::new();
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
    assert!(manifest.entry(UIAuthoringEntryKind::Element, "alpha-widget").is_some());
    assert!(manifest.entry(UIAuthoringEntryKind::Element, "zeta-widget").is_some());
}

fn beta_fragment() -> UIAuthoringFragment {
    SampleContributor {
        owner: "acacia-beta",
        element: "beta-widget",
        schema_version: 1,
    }
    .fragment()
}

#[test]
fn registry_takes_fragment_functions_and_closures() {
    let mut registry = UIAuthoringRegistry::new();
    registry.register(|| {
        SampleContributor {
            owner: "acacia-gamma",
            element: "gamma-widget",
            schema_version: 1,
        }
        .fragment()
    });
    registry.register_fragment(beta_fragment);

    assert_eq!(owners(&registry.fragments()), ["acacia-beta", "acacia-gamma"]);
    let manifest = registry.manifest().expect("contributors merge cleanly");
    assert!(manifest.entry(UIAuthoringEntryKind::Element, "beta-widget").is_some());
    assert!(manifest.entry(UIAuthoringEntryKind::Element, "gamma-widget").is_some());
}

#[test]
fn registry_rejects_conflicting_fragments_for_the_same_owner() {
    let mut registry = UIAuthoringRegistry::new();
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
