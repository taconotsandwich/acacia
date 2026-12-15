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

#[test]
fn sample_catalog_rejects_an_unsupported_schema() {
    let unsupported = CATALOG_SCHEMA + 1;
    let file = CatalogFile {
        schema: unsupported,
        default: CANONICAL_SAMPLE_IDS[0].into(),
        samples: Vec::new(),
    };
    let Err(error) = validate_catalog(PathBuf::new(), file) else {
        panic!("unsupported sample catalog schema accepted");
    };
    assert!(
        matches!(
            error,
            ProjectError::UnsupportedCatalogSchema { actual, expected }
                if actual == unsupported && expected == CATALOG_SCHEMA
        ),
        "{error}"
    );
}

/// A sample commits the tracked baseline a real import publishes: its registry
/// and a manifest recording every bound source. The objects those records name
/// live only in the machine-local store, which neither a checkout nor a project
/// scaffolded from the sample ships, so each record must read as stale -- what
/// asks the first import to rebuild it -- and never as a broken store.
#[test]
fn committed_sample_baselines_read_their_missing_outputs_as_stale() {
    let target = acacia_asset::ImportTarget::for_role("web", acacia_asset::ImportRole::Client).unwrap();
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
        assert!(
            store.is_baseline(),
            "sample '{}' ships more than its baseline",
            template.id
        );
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
fn bundled_presets_carry_each_samples_label_description_and_icon() {
    let presets = bundled_template_presets().unwrap();
    assert_eq!(
        presets[0],
        TemplatePreset {
            id: "sample-3d-minimal".into(),
            label: "3D Minimal".into(),
            description: "A 3D world with a camera and a directional light".into(),
            icon: "cube".into(),
        }
    );
    let icons = presets.iter().map(|preset| preset.icon.as_str()).collect::<Vec<_>>();
    assert_eq!(
        icons,
        [
            "cube",
            "squares-2x2",
            "wrench-screwdriver",
            "code-bracket",
            "document-text"
        ]
    );
    assert!(presets.iter().all(|preset| !preset.description.trim().is_empty()));
}

#[test]
fn a_sample_with_a_blank_label_description_or_icon_is_rejected() {
    let root = tempfile::tempdir().unwrap();
    for field in ["label", "description", "icon"] {
        let mut samples = CANONICAL_SAMPLE_IDS
            .iter()
            .zip(0..)
            .map(|(id, order)| CatalogSample {
                id: (*id).into(),
                label: "Label".into(),
                description: "Sets up a world".into(),
                icon: "cube".into(),
                order,
            })
            .collect::<Vec<_>>();
        *match field {
            "label" => &mut samples[0].label,
            "description" => &mut samples[0].description,
            _ => &mut samples[0].icon,
        } = " ".into();
        let file = CatalogFile {
            schema: CATALOG_SCHEMA,
            default: CANONICAL_SAMPLE_IDS[0].into(),
            samples,
        };
        let Err(error) = validate_catalog(root.path().to_path_buf(), file) else {
            panic!("a blank {field} is accepted");
        };
        assert!(
            matches!(
                error,
                ProjectError::EmptySampleField { ref id, field: err_field }
                    if id == CANONICAL_SAMPLE_IDS[0] && err_field == field
            ),
            "{error}"
        );
    }
}
