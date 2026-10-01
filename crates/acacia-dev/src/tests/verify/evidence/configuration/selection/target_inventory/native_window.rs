use super::*;

#[test]
fn native_window_coverage_preserves_libtest_targets_and_accounts_for_manual_harness() {
    let root = crate::workspace_root().expect("workspace root");
    let inventory = CargoInventory::workspace(&root).expect("workspace Cargo target inventory");
    let steps = all_steps();
    let errors = validate_catalog(&inventory, &steps);
    assert!(
        errors.is_empty(),
        "window command coverage is invalid: {errors:?}"
    );
    assert!(!package_coverage::breadth_packages(&inventory)
        .unwrap()
        .contains("acacia-winit"));
    let window_omissions = omissions::target_omissions(&inventory, &steps)
        .into_iter()
        .filter(|target| target.starts_with("acacia-winit:"))
        .collect::<Vec<_>>();
    assert_eq!(
        window_omissions,
        [
            "acacia-winit:custom-test:native_lifecycle",
            "acacia-winit:example:ios_scene_lifecycle",
            "acacia-winit:example:multi_window",
        ]
    );

    let without_docs = steps
        .iter()
        .filter(|step| step.id.as_str() != "fast.window-docs")
        .cloned()
        .collect::<Vec<_>>();
    let errors = omissions::validate_deferred_target_ledger(&inventory, &without_docs);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("acacia-winit:doc:acacia_winit")),
        "removing documentation coverage must fail: {errors:?}"
    );

    let mut broadened = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.window-library")
        .unwrap()
        .clone();
    broadened.args.retain(|argument| *argument != "--lib");
    assert!(
        broadened.configuration_error().is_some(),
        "a package-wide command cannot claim the opt-in custom harness as library evidence"
    );
}
