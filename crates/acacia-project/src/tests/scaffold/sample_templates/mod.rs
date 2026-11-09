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

/// A sample commits the tracked baseline a real import publishes: its registry
/// and a manifest recording every bound source. The objects those records name
/// live only in the machine-local store, which neither a checkout nor a project
/// scaffolded from the sample ships, so each record must read as stale -- what
/// asks the first import to rebuild it -- and never as a broken store.
#[test]
fn committed_sample_baselines_read_their_missing_outputs_as_stale() {
    let target =
        acacia_asset::ImportTarget::for_role("web", acacia_asset::ImportRole::Client).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for template in &load_catalog().unwrap().templates {
        let project = dir.path().join(&template.id);
        crate::scaffold::create_project(
            &project,
            &template.id,
            crate::scaffold::ScaffoldOptions {
                template_id: template.id.clone(),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();
        let store = acacia_asset::ProjectImportStore::open(&project).unwrap();
        assert!(store.is_baseline(), "sample '{}' ships more than its baseline", template.id);
        let manifest = store
            .manifest(&target)
            .unwrap_or_else(|| panic!("sample '{}' commits no web client import", template.id));
        for entry in store.registry().all_entries() {
            if entry.importer().is_some() && !entry.key().is_editor_only() {
                assert!(
                    manifest.get(entry.key()).is_some(),
                    "sample '{}' commits no import record for '{}'",
                    template.id,
                    entry.path()
                );
            }
        }
        for record in manifest.all_records() {
            assert!(
                !store.record_outputs_are_valid(record).unwrap(),
                "sample '{}' resolves an output no checkout ships",
                template.id
            );
        }
    }
}

#[test]
fn legacy_template_names_are_rejected() {
    for id in ["default", "2d", "3d", "scaffold-project", "2D-MINIMAL"] {
        assert!(resolve_template(id).is_err(), "{id} must not resolve");
    }
}
