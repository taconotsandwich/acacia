use super::*;

fn fixture() -> ManagedSourceCatalog {
    ManagedSourceCatalog {
        projects: PROJECTS
            .iter()
            .map(|project| ManagedProjectSources {
                project: (*project).to_string(),
                excluded_directories: vec!["obj".into(), "bin".into(), "Tests".into()],
                groups: vec![
                    ManagedSourceGroup {
                        requirements: vec![vec![
                            "acacia-navigation2d".into(),
                            "acacia-navigation3d".into(),
                        ]],
                        files: vec!["Navigation/Common.cs".into()],
                    },
                    ManagedSourceGroup {
                        requirements: vec![vec!["acacia-navigation3d".into()]],
                        files: vec!["Navigation/Builder.cs".into()],
                    },
                ],
            })
            .collect(),
    }
}

#[test]
fn shared_sources_remain_available_without_enabling_the_other_owner() {
    let project = &fixture().projects[0];
    assert!(project.selected_files(&BTreeSet::new()).is_empty());
    assert_eq!(
        project.selected_files(&BTreeSet::from(["acacia-navigation2d".into()])),
        BTreeSet::from(["Navigation/Common.cs".into()])
    );
    assert_eq!(
        project.selected_files(&BTreeSet::from(["acacia-navigation3d".into()])),
        project.all_files()
    );
}

#[test]
fn overlapping_gates_require_every_clause() {
    let mut group = fixture().projects.remove(0).groups.remove(0);
    group.requirements.push(vec!["acacia-post".into()]);
    assert!(!group.enabled(&BTreeSet::from(["acacia-navigation2d".into()])));
    assert!(!group.enabled(&BTreeSet::from(["acacia-post".into()])));
    assert!(group.enabled(&BTreeSet::from([
        "acacia-navigation2d".into(),
        "acacia-post".into()
    ])));
}

#[test]
fn invalid_ownership_cannot_be_generated() {
    let mut catalog = fixture();
    catalog.projects[0].groups[1].files = vec!["Navigation/Common.cs".into()];
    let text = encode(&catalog);
    assert!(ManagedSourceCatalog::parse(&text)
        .unwrap_err()
        .contains("conflicting source ownership"));
    catalog.projects[0].groups[1].files = vec!["../Outside.cs".into()];
    assert!(ManagedSourceCatalog::parse(&encode(&catalog)).is_err());
}

fn encode(catalog: &ManagedSourceCatalog) -> String {
    let mut text = String::new();
    for project in &catalog.projects {
        text.push_str(&format!(
            "[[projects]]\nproject = {:?}\nexcluded_directories = {:?}\n",
            project.project, project.excluded_directories
        ));
        for group in &project.groups {
            text.push_str(&format!(
                "[[projects.groups]]\nrequirements = {:?}\nfiles = {:?}\n",
                group.requirements, group.files
            ));
        }
    }
    text
}

#[test]
fn new_files_and_removed_files_break_the_inventory_contract() {
    let root =
        std::env::temp_dir().join(format!("acacia-managed-inventory-{}", std::process::id()));
    let catalog = fixture();
    for project in &catalog.projects {
        let directory = root.join(&project.project).parent().unwrap().to_path_buf();
        std::fs::create_dir_all(directory.join("Navigation")).unwrap();
        std::fs::write(directory.join("Navigation/Common.cs"), "").unwrap();
        std::fs::write(directory.join("Unclassified.cs"), "").unwrap();
    }
    let result = catalog.inventory_mismatches(&root);
    std::fs::remove_dir_all(root).unwrap();
    let failures = result.unwrap();
    assert_eq!(failures.len(), 4);
    assert!(failures
        .iter()
        .any(|failure| failure.contains("unclassified source Unclassified.cs")));
    assert!(failures
        .iter()
        .any(|failure| failure.contains("missing owned source Navigation/Builder.cs")));
}

#[test]
fn workspace_managed_rules_match_catalog_and_sources() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    for report in sync_reports(root, false).unwrap() {
        assert!(
            report.mismatches.is_empty(),
            "{}: {:?}",
            report.name,
            report.mismatches
        );
    }
}

#[test]
fn matrix_covers_profiles_and_every_package_with_resolved_defines() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let matrix = profile_matrix(root, &[]).unwrap();
    let selections = matrix
        .iter()
        .flat_map(|case| &case.selections)
        .collect::<BTreeSet<_>>();
    for package in crate::catalog() {
        assert!(selections.contains(&format!("package-{}", package.id)));
    }
    for profile in
        crate::list_editor_build_profiles(&crate::editor_build_profile_root(root)).unwrap()
    {
        assert!(selections.contains(&format!("profile-{}", profile.id)));
    }
    for case in &matrix {
        if case.editor {
            let runtime = matrix
                .iter()
                .find(|other| other.packages == case.packages && !other.editor);
            assert!(
                runtime.is_some(),
                "editor selections must also cover runtime Engine compilation"
            );
        }
        let resolved =
            crate::resolve_custom_editor_build_packages(case.packages.iter().filter(|package| {
                crate::package_spec(package).unwrap().kind != crate::EnginePackageKind::Required
            }))
            .unwrap();
        assert_eq!(
            case.defines,
            crate::managed_engine_package_defines(&resolved)
        );
    }
}

#[test]
fn matrix_discovers_custom_profiles_and_accepts_external_files_and_package_lists() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let root = std::env::temp_dir().join(format!(
        "acacia-custom-profile-matrix-{}",
        std::process::id()
    ));
    let directory = crate::editor_build_profile_root(&root);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::create_dir_all(root.join(CATALOG_PATH).parent().unwrap()).unwrap();
    std::fs::copy(workspace.join(CATALOG_PATH), root.join(CATALOG_PATH)).unwrap();
    let profile = |id| {
        format!("schema = 1\nid = \"{id}\"\nname = \"Custom\"\npackages = [\"acacia-rendering2d\", \"acacia-input\"]\n")
    };
    std::fs::write(directory.join("custom.toml"), profile("custom")).unwrap();
    let external = root.join("external.toml");
    std::fs::write(&external, profile("external")).unwrap();
    let matrix = profile_matrix(
        &root,
        &[
            external.display().to_string(),
            "acacia-input,acacia-rendering2d".into(),
        ],
    )
    .unwrap();
    std::fs::remove_dir_all(root).unwrap();
    for selection in [
        "profile-custom",
        "selection-0-external",
        "selection-1-custom",
    ] {
        let case = matrix
            .iter()
            .find(|case| case.selections.contains(&selection.to_string()))
            .unwrap();
        assert!(case.packages.contains(&"acacia-rendering2d".into()));
        assert!(!case.packages.contains(&"acacia-navigation2d".into()));
        assert!(!case.packages.contains(&"acacia-navigation3d".into()));
    }
}
