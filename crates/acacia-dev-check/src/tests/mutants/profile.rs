use super::*;

fn custom() -> EngineProfile {
    EngineProfile {
        selector: "acacia-physics2d".to_string(),
        label: "custom".to_string(),
        source: "given".to_string(),
        enabled: ["acacia-core", "acacia-physics", "acacia-physics2d"]
            .map(str::to_string)
            .to_vec(),
    }
}

#[test]
fn a_profile_names_its_label_source_and_package_count() {
    let profile = custom();
    assert_eq!(profile.describe(), "custom (given, 3 packages)");
    assert_eq!(profile.arguments(), ["--engine-profile", "acacia-physics2d"]);
    assert_eq!(
        profile.announce(),
        "==> Engine profile custom (given, 3 packages); every just plan and just check gets --engine-profile \
         acacia-physics2d"
    );
    let same = EngineProfile {
        label: "given".to_string(),
        ..custom()
    };
    assert_eq!(same.describe(), "given (3 packages)");
    let core = EngineProfile {
        selector: "core".to_string(),
        label: "core".to_string(),
        source: "default".to_string(),
        enabled: vec!["acacia-core".to_string()],
    };
    assert_eq!(core.describe(), "core (default, 1 package)");
}

#[test]
fn no_selector_resolves_the_core_default() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let default = resolve(&root, None).unwrap();
    assert_eq!(
        (
            default.selector.as_str(),
            default.label.as_str(),
            default.source.as_str()
        ),
        ("core", "core", "default")
    );
    assert_eq!(default.enabled, ["acacia-core"]);
    assert_eq!(default.arguments(), ["--engine-profile", "core"]);
    assert_eq!(
        default.announce(),
        "==> Engine profile core (default, 1 package); every just plan and just check gets --engine-profile core"
    );
}

#[test]
fn a_given_selector_wins_and_full_runs_only_when_named() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let given = resolve(&root, Some(" 2d ")).unwrap();
    assert_eq!(given.selector, "2d");
    assert_eq!((given.label.as_str(), given.source.as_str()), ("2d", "given"));

    let cloth = resolve(&root, Some("acacia-cloth")).unwrap();
    assert_eq!(
        (cloth.label.as_str(), cloth.selector.as_str()),
        ("custom", "acacia-cloth")
    );
    assert!(cloth.enabled.iter().any(|id| id == "acacia-cloth"), "{cloth:?}");

    let full = resolve(&root, Some("full")).unwrap();
    assert_eq!((full.label.as_str(), full.selector.as_str()), ("full", "full"));
    let default = resolve(&root, None).unwrap();
    assert!(full.enabled.len() > default.enabled.len());

    // The selector a run passes on selects the same packages again.
    for profile in [&default, &given, &cloth, &full] {
        let again = resolve(&root, Some(&profile.selector)).unwrap();
        assert_eq!(again.enabled, profile.enabled, "{}", profile.selector);
        assert_eq!(again.selector, profile.selector);
    }
    assert!(resolve(&root, Some("acacia-does-not-exist")).is_err());
}
