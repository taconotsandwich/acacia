use super::*;

#[test]
fn a_requested_package_the_build_lacks_is_named_with_its_features() {
    let missing = first_uncompiled_package(
        CargoFeatureContext::Import,
        "acacia-rendering,acacia-rendering2d",
        ["acacia-rendering2d", "acacia-audio", "acacia-graph"],
    )
    .expect("audio is not in the compiled list");
    assert_eq!(missing.package, "acacia-audio");
    assert_eq!(missing.features, ["acacia-audio"]);
}

#[test]
fn a_package_with_no_features_in_the_context_needs_nothing_compiled() {
    assert!(
        cargo_features_for_package(CargoFeatureContext::Import, "acacia-platform-linux").is_empty()
    );
    assert_eq!(
        first_uncompiled_package(CargoFeatureContext::Import, "", ["acacia-platform-linux"]),
        None
    );
}

#[test]
fn every_package_passes_when_the_build_reports_it() {
    let compiled = crate::catalog()
        .iter()
        .map(|spec| spec.id)
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        first_uncompiled_package(
            CargoFeatureContext::EditorRuntime,
            &compiled,
            crate::catalog().iter().map(|spec| spec.id)
        ),
        None
    );
}
