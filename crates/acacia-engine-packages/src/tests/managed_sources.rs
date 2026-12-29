use super::*;

fn fixture() -> ManagedSourceCatalog {
    ManagedSourceCatalog {
        generated_types: Vec::new(),
        projects: MANAGED_PROJECTS
            .iter()
            .map(|(project, _)| ManagedProjectSources {
                project: (*project).to_string(),
                excluded_directories: vec!["obj".into(), "bin".into(), "Tests".into()],
                groups: vec![
                    ManagedSourceGroup {
                        requirements: vec![vec!["acacia-navigation2d".into(), "acacia-navigation3d".into()]],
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
    assert!(group.enabled(&BTreeSet::from(["acacia-navigation2d".into(), "acacia-post".into()])));
}

#[test]
fn invalid_ownership_cannot_be_generated() {
    let mut catalog = fixture();
    catalog.projects[0].groups[1].files = vec!["Navigation/Common.cs".into()];
    let text = encode(&catalog);
    assert!(matches!(
        ManagedSourceCatalog::parse(&text),
        Err(ManagedSourceError::ConflictingSourceOwnership { .. })
    ));
    catalog.projects[0].groups[1].files = vec!["../Outside.cs".into()];
    assert!(matches!(
        ManagedSourceCatalog::parse(&encode(&catalog)),
        Err(ManagedSourceError::InvalidManagedSource { .. })
    ));
    catalog.projects[0].groups[1].files = vec!["../Shared/XxHash64.cs".into()];
    let mut without_tests = catalog.clone();
    without_tests.projects.pop();
    assert!(matches!(
        ManagedSourceCatalog::parse(&encode(&without_tests)),
        Err(ManagedSourceError::IncompleteProjectCoverage)
    ));
    let parsed = ManagedSourceCatalog::parse(&encode(&catalog)).unwrap();
    let props = parsed.projects[0].generated_props();
    assert!(props.contains("<Compile Include=\"../Shared/XxHash64.cs\" Link=\"Shared/XxHash64.cs\" />"));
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
    let root = std::env::temp_dir().join(format!("acacia-managed-inventory-{}", std::process::id()));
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
    assert_eq!(failures.len(), 2 * MANAGED_PROJECTS.len());
    assert!(
        failures
            .iter()
            .any(|failure| failure.contains("unclassified source Unclassified.cs"))
    );
    assert!(
        failures
            .iter()
            .any(|failure| failure.contains("missing owned source Navigation/Builder.cs"))
    );
}

#[test]
fn workspace_managed_rules_match_catalog_and_sources() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    for report in sync_reports(root, false).unwrap() {
        assert!(report.mismatches.is_empty(), "{}: {:?}", report.name, report.mismatches);
    }
}

#[test]
fn networking_sources_are_selected_only_with_the_networking_package() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let catalog = ManagedSourceCatalog::load(root).unwrap();
    let engine = catalog
        .projects
        .iter()
        .find(|project| project.project == PROJECTS[0])
        .unwrap();
    const NETWORKING_ROOT_FILES: &[&str] = &[
        "ClientAttribute.cs",
        "ClientOnlyAttribute.cs",
        "ClientRpcAttribute.cs",
        "NetMessageAttribute.cs",
        "NetworkContractAttribute.cs",
        "ReplicatedAttribute.cs",
        "RpcTarget.cs",
        "ServerAttribute.cs",
        "ServerOnlyAttribute.cs",
        "ServerRpcAttribute.cs",
    ];
    let networking = engine
        .all_files()
        .into_iter()
        .filter(|file| file.starts_with("Networking/") || NETWORKING_ROOT_FILES.contains(&file.as_str()))
        .collect::<BTreeSet<_>>();
    assert!(!networking.is_empty());

    let mut packages = crate::resolve_engine_packages(["acacia-ui"])
        .unwrap()
        .enabled()
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    let without_networking = engine.selected_files(&packages);
    assert!(without_networking.is_disjoint(&networking));

    packages.insert("acacia-networking".into());
    let with_networking = engine.selected_files(&packages);
    assert!(networking.is_subset(&with_networking));
    assert!(without_networking.is_subset(&with_networking));
}

#[test]
fn engine_tests_are_selected_only_with_the_packages_they_test() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let catalog = ManagedSourceCatalog::load(root).unwrap();
    let tests = catalog
        .projects
        .iter()
        .find(|project| project.project == MANAGED_PROJECTS[2].0)
        .unwrap();
    let core = BTreeSet::from(["acacia-core".to_string()]);
    let timeline = crate::resolve_engine_packages(["acacia-timeline"])
        .unwrap()
        .enabled()
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    let common = tests.selected_files(&core);
    assert!(common.contains("SourceGeneratorTests.AggregateInheritance.cs"));
    assert!(!common.contains("TimelineTomlTextTests.cs"));
    let with_timeline = tests.selected_files(&timeline);
    assert!(with_timeline.contains("TimelineTomlTextTests.cs"));
    assert!(common.is_subset(&with_timeline));
    assert!(!tests.generated_props().contains(EDITOR_OWNER_METADATA));
}

#[test]
fn editor_owner_keeps_only_clauses_the_editor_lacks() {
    let editor = editor_packages();
    let owner = |requirements: &[&[&str]]| {
        ManagedSourceGroup {
            requirements: requirements
                .iter()
                .map(|clause| clause.iter().map(|package| (*package).into()).collect())
                .collect(),
            files: vec!["Owned.cs".into()],
        }
        .editor_owner(&editor)
    };
    assert_eq!(owner(&[]), "");
    assert_eq!(owner(&[&["acacia-rendering"], &["acacia-ui"]]), "");
    assert_eq!(
        owner(&[&["acacia-terrain2d"], &["acacia-rendering"], &["acacia-ui"]]),
        "acacia-terrain2d"
    );
    assert_eq!(
        owner(&[&["acacia-navigation2d", "acacia-navigation3d"], &["acacia-post"]]),
        "acacia-navigation2d|acacia-navigation3d,acacia-post"
    );
}

#[test]
fn editor_props_name_the_packages_that_own_editor_surfaces() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let catalog = ManagedSourceCatalog::load(root).unwrap();
    let props = |project: &str| {
        catalog
            .projects
            .iter()
            .find(|candidate| candidate.project == project)
            .unwrap()
            .generated_props()
    };
    let editor = props(PROJECTS[1]);
    assert!(
        editor.contains("<CompilerVisibleItemMetadata Include=\"Compile\" MetadataName=\"AcaciaEnginePackages\" />")
    );
    for (file, owner) in [
        ("Terrain2D/Terrain2DPointOverlay.cs", "acacia-terrain2d"),
        ("Terrain2D/Terrain2DShapeTool.cs", "acacia-terrain2d"),
        ("Tilemap/TilemapPaletteOverlay.cs", "acacia-tilemap|acacia-tilemap3d"),
        ("Tilemap2D/Tilemap2DPaintTool.cs", "acacia-tilemap"),
        ("Tilemap3D/Tilemap3DPaintTool.cs", "acacia-tilemap3d"),
    ] {
        assert!(
            editor.contains(&format!(
                "<Compile Include=\"{file}\" AcaciaEnginePackages=\"{owner}\" />"
            )),
            "{file}"
        );
    }
    assert!(editor.contains("<Compile Include=\"Authoring/BuiltinEditorDeclarations.cs\" />"));
    assert!(!props(PROJECTS[0]).contains("AcaciaEnginePackages"));
}

#[test]
fn props_condition_mismatches_checks_nested_conditions_and_rejects_wrong_selection() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let project = &fixture().projects[0];
    let nav2d = managed_engine_package_define("acacia-navigation2d");
    let nav3d = managed_engine_package_define("acacia-navigation3d");
    let nested_props = format!(
        "<Project>\n  \
         <ItemGroup Condition=\"'$(AcaciaEnginePackageDefines)' == '' Or \
         ((($([System.String]::Concat(';', '$(AcaciaEnginePackageDefines)', ';').Contains(';{nav2d};')) \
         Or $([System.String]::Concat(';', '$(AcaciaEnginePackageDefines)', ';').Contains(';{nav3d};')))))\">\n    \
         <Compile Include=\"Navigation/Common.cs\" />\n  \
         </ItemGroup>\n  \
         <ItemGroup Condition=\"'$(AcaciaEnginePackageDefines)' == '' Or \
         (($([System.String]::Concat(';', '$(AcaciaEnginePackageDefines)', ';').Contains(';{nav3d};'))))\">\n    \
         <Compile Include=\"Navigation/Builder.cs\" />\n  \
         </ItemGroup>\n\
         </Project>\n"
    );
    let ok_mismatches = props_condition_mismatches(root, project, &nested_props);
    assert!(
        ok_mismatches.is_empty(),
        "nested matching conditions must not report mismatches: {ok_mismatches:?}"
    );

    let wrong_props = "<Project>\n  <ItemGroup>\n    \
                       <Compile Include=\"Navigation/Common.cs\" />\n    \
                       <Compile Include=\"Navigation/Builder.cs\" />\n  \
                       </ItemGroup>\n</Project>\n";
    let mismatches = props_condition_mismatches(root, project, wrong_props);
    assert!(!mismatches.is_empty());
}
