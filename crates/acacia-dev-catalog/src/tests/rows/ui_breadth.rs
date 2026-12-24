use crate::{
    cargo_inventory::CargoInventory,
    cargo_selection::{ExecutingTarget, command_selection, enabled_features, explicitly_selected_targets, runs_test},
    step_catalog::live_catalog_steps,
};

#[test]
fn editor_app_breadth_parts_cover_every_enabled_editor_ui_case_once() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let inventory = CargoInventory::workspace(&root).unwrap();
    let package = &inventory.packages["acacia-editor-app"];
    let steps = live_catalog_steps();
    let parts = steps
        .iter()
        .filter(|step| step.id.starts_with("breadth.acacia-editor-app."))
        .collect::<Vec<_>>();
    let whole = command_selection(&[
        "test",
        "-p",
        "acacia-editor-app",
        "--no-default-features",
        "--features",
        "editor-package-acacia-editor,import-worker-fixtures",
    ])
    .unwrap();
    let enabled = enabled_features("acacia-editor-app", package, &whole.cargo).unwrap();
    let target = package
        .targets
        .iter()
        .find(|target| target.name == "editor_ui")
        .unwrap();
    let cases = target.ungated_tests.iter().chain(
        target
            .module_feature_gates
            .values()
            .filter(|module| module.predicate.matches(&enabled))
            .flat_map(|module| &module.tests),
    );
    for case in cases.filter(|case| runs_test(&whole, &enabled, case)) {
        let owners = parts
            .iter()
            .filter(|part| {
                let args = part.args();
                let selection = command_selection(&args).unwrap();
                (selection.cargo.targets.is_empty() && target.tested_by_default
                    || explicitly_selected_targets(package, &enabled, &selection.cargo)
                        .contains(&ExecutingTarget::IntegrationTest("editor_ui".to_owned())))
                    && runs_test(&selection, &enabled, case)
            })
            .map(|part| &part.id)
            .collect::<Vec<_>>();
        assert_eq!(owners.len(), 1, "{}: {owners:?}", case.name);
    }
}
