use super::*;

#[test]
fn default_check_requires_the_general_managed_contract() {
    let steps = acacia_dev_catalog::step_catalog::live_catalog_steps();
    let contract = steps
        .iter()
        .find(|step| {
            step.tiers.iter().any(|tier| tier == "fast")
                && step
                    .command
                    .windows(2)
                    .any(|words| words == ["packages", "managed"])
        })
        .expect("default check must enforce the general managed package contract");
    assert_eq!(
        contract.command,
        [
            "cargo",
            "run",
            "-p",
            "acacia-dev-check",
            "--",
            "packages",
            "managed"
        ]
    );
    assert_eq!(contract.host.as_deref(), Some("dev-support-environment"));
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
    assert_eq!(
        input.sources.len(),
        sources
            .projects
            .iter()
            .map(|project| project.all_files().len())
            .sum::<usize>()
    );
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
