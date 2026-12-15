// Unit coverage for the scripting-package x C#-sources validation matrix
// (build/scripting_package.rs). Pure decision logic: no filesystem, no builds.

fn packages_with_scripting() -> acacia_engine_packages::ResolvedEnginePackages {
    // Construct from the literal package id (not the module's private constant)
    // so a typo in that constant is caught by the enabled-combo assertions below.
    acacia_engine_packages::resolve_engine_packages(["acacia-script-cs"]).unwrap()
}

fn packages_without_scripting() -> acacia_engine_packages::ResolvedEnginePackages {
    acacia_engine_packages::resolve_engine_packages(Vec::<&str>::new()).unwrap()
}

#[test]
fn enabled_with_sources_is_the_normal_managed_path() {
    let decision =
        validate_scripting_package(&packages_with_scripting(), true, Path::new("assets/scripts/csharp"))
            .expect("enabled + present must be allowed");
    assert_eq!(decision, ScriptingValidation::Proceed);
}

#[test]
fn disabled_without_sources_is_the_pure_rust_path() {
    let decision = validate_scripting_package(
        &packages_without_scripting(),
        false,
        Path::new("assets/scripts/csharp"),
    )
    .expect("disabled + absent must be allowed");
    assert_eq!(decision, ScriptingValidation::Proceed);
}

#[test]
fn enabled_without_sources_hints_the_host_is_strippable() {
    let decision = validate_scripting_package(
        &packages_with_scripting(),
        false,
        Path::new("assets/scripts/csharp"),
    )
    .expect("enabled + absent must be allowed");
    assert_eq!(decision, ScriptingValidation::HintHostStrippable);
}

#[test]
fn disabled_with_sources_is_a_hard_error_naming_both_facts_and_fixes() {
    let err = validate_scripting_package(
        &packages_without_scripting(),
        true,
        Path::new("game/assets/scripts/csharp"),
    )
    .expect_err("disabled + present must fail");
    assert!(
        matches!(
            err,
            BuildError::ManagedBuild(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ManagedBuildError::ScriptingPackageDisabledWithSources {
                        package,
                        dir,
                    } if *package == "acacia-script-cs" && dir == Path::new("game/assets/scripts/csharp")
                )
        ),
        "unexpected error: {err:?}"
    );
    let message = err.to_string();
    // Fact 1: the package is off.
    assert!(message.contains("acacia-script-cs"), "{message}");
    assert!(message.contains("disabled"), "{message}");
    // Fact 2: C# sources are present, and where.
    assert!(message.contains("game/assets/scripts/csharp"), "{message}");
    // Fix A: re-enable the package.
    assert!(message.contains("[engine.packages]"), "{message}");
    // Fix B: remove the sources.
    assert!(message.contains("remove"), "{message}");
}
