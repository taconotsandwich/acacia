use super::*;

#[test]
fn workspace_catalog_is_exact_and_ordered() {
    let catalog = load_catalog().unwrap();
    let ids = catalog
        .templates
        .iter()
        .map(|template| template.id.as_str())
        .collect::<Vec<_>>();

    assert_eq!(catalog.default, "sample-3d-minimal");
    assert_eq!(
        ids,
        [
            "sample-3d-minimal",
            "sample-2d-minimal",
            "sample-core",
            "sample-rust-minimal",
            "sample-nostd-minimal"
        ]
    );
}

/// A sample's `imports/objects` directory is gitignored, so an output blob a
/// manifest names can never be committed beside it. A committed manifest that
/// still records outputs resolves to a blob no checkout has, and the first
/// import of the sample -- or of any project scaffolded from it, which copies
/// the cache verbatim -- fails looking that blob up.
#[test]
fn committed_sample_generations_record_no_outputs() {
    let catalog = load_catalog().unwrap();
    for template in &catalog.templates {
        let generations = template.source_dir.join("imports/generations");
        for generation in std::fs::read_dir(&generations).unwrap() {
            let manifests = generation.unwrap().path().join("manifests");
            for manifest in std::fs::read_dir(&manifests).unwrap() {
                let path = manifest.unwrap().path();
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(
                    !text.contains("object_sha256"),
                    "sample '{}' commits an import manifest naming an output blob, \
                     but objects/ is gitignored and never committed: {}",
                    template.id,
                    path.display()
                );
            }
        }
    }
}

#[test]
fn legacy_template_names_are_rejected() {
    for id in ["default", "2d", "3d", "scaffold-project", "2D-MINIMAL"] {
        assert!(resolve_template(id).is_err(), "{id} must not resolve");
    }
}
