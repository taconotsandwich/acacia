use super::*;

#[test]
fn default_check_requires_the_general_managed_contract() {
    let steps = acacia_dev_catalog::step_catalog::live_catalog_steps();
    let contract = steps
        .iter()
        .find(|step| step.tiers.iter().any(|tier| tier == "fast") && step.command.iter().any(|word| word == "managed"))
        .expect("default check must enforce the general managed package contract");
    assert_eq!(
        contract.command,
        ["cargo", "run", "-p", "acacia-dev-packages", "--locked", "--", "managed"]
    );
    assert_eq!(contract.host, "any-dev-only-host");
}

#[test]
fn contract_input_covers_owned_sources_and_catalog_dependencies() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let input = contract_input(root).unwrap();
    let sources = ManagedSourceCatalog::load(root).unwrap();
    let markers = marker_sources(root).unwrap();
    assert_eq!(
        input.sources.len(),
        sources
            .projects
            .iter()
            .filter(|project| PROJECTS.contains(&project.project.as_str()))
            .map(|project| project.all_files().len())
            .sum::<usize>()
            + markers.len()
    );
    assert!(input.sources.iter().all(|source| !source.path.contains("/Tests/")));
    for package in catalog() {
        let projected = input
            .packages
            .iter()
            .find(|projected| projected.id == package.id)
            .unwrap();
        assert_eq!(projected.requires, package.requires);
    }
}

#[test]
fn contract_input_compiles_the_marker_attributes_under_every_selection() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let markers = marker_sources(root).unwrap();
    let names: Vec<_> = markers
        .iter()
        .map(|path| path.file_name().unwrap().to_str().unwrap())
        .collect();
    assert!(names.contains(&"NoRustTwinAttribute.cs"), "{names:?}");
    assert!(names.contains(&"EmbeddedAttribute.cs"), "{names:?}");
    let input = contract_input(root).unwrap();
    for marker in &markers {
        let source = input
            .sources
            .iter()
            .find(|source| source.path == marker.display().to_string())
            .unwrap_or_else(|| panic!("{} is not in the contract input", marker.display()));
        assert!(source.requirements.is_empty());
        assert!(!source.editor_only);
    }
    let props = std::fs::read_to_string(root.join("Directory.Build.props")).unwrap();
    assert!(
        props.contains(&format!("$(MSBuildThisFileDirectory){MARKERS}/*.cs")),
        "Directory.Build.props compiles the markers from {MARKERS}"
    );
}

#[test]
fn marker_sources_lists_only_the_sorted_cs_files() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join(MARKERS);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("B.cs"), "").unwrap();
    std::fs::write(directory.join("A.cs"), "").unwrap();
    std::fs::write(directory.join("notes.txt"), "").unwrap();
    assert_eq!(
        marker_sources(root.path()).unwrap(),
        [directory.join("A.cs"), directory.join("B.cs")]
    );
    assert!(marker_sources(&root.path().join("missing")).is_err());
}

#[test]
fn generated_source_selection_is_valid_xml() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    for project in ManagedSourceCatalog::load(root).unwrap().projects {
        roxmltree::Document::parse(&project.generated_props()).unwrap();
    }
}
