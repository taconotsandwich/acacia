use super::*;

#[test]
fn needs_are_parsed_and_unknown_or_duplicate_names_are_rejected() {
    let step = |needs: &str| {
        recipe(
            json!([{ "metadata": ["id=fixture.step", "host=any", format!("needs={needs}")] }]),
            &["cargo build"],
        )
    };
    let steps = load_recipes(json!({"a": step("dotnet,env:ACACIA_VIDEO_SOAK_MEDIA")})).unwrap();
    assert_eq!(steps[0].needs, owned(&["dotnet", "env:ACACIA_VIDEO_SOAK_MEDIA"]));
    for (value, expected) in [
        (
            "unknown",
            acacia_dev_support::step_needs::StepNeedError::Unknown {
                need: "unknown".to_owned(),
            },
        ),
        (
            "env:UNKNOWN",
            acacia_dev_support::step_needs::StepNeedError::Unknown {
                need: "env:UNKNOWN".to_owned(),
            },
        ),
        (
            "dotnet,",
            acacia_dev_support::step_needs::StepNeedError::Unknown { need: String::new() },
        ),
        (
            "dotnet,dotnet",
            acacia_dev_support::step_needs::StepNeedError::Duplicate {
                need: "dotnet".to_owned(),
            },
        ),
        (
            "",
            acacia_dev_support::step_needs::StepNeedError::Unknown { need: String::new() },
        ),
    ] {
        let error = load_recipes(json!({"a": step(value)})).unwrap_err();
        assert!(
            matches!(
                &error,
                StepCatalogError::InvalidRecipe(RecipeError::StepNeeds { source, .. }) if source == &expected
            ),
            "{value}: {error}"
        );
    }
}

fn invoked_needs(step: &CatalogStep) -> BTreeSet<&'static str> {
    let mut needs = BTreeSet::new();
    for line in step.lines.iter().chain(std::iter::once(&step.command)) {
        for pair in line.windows(2) {
            let need = match (pair[0].as_str(), pair[1].as_str()) {
                ("dotnet", _) => "dotnet",
                ("cargo", "deny") => "cargo-deny",
                ("cargo", "hack") | ("--", "feature-check") => "cargo-hack",
                ("cargo", "llvm-cov") => "cargo-llvm-cov",
                ("cargo" | "just", "machete") => "cargo-machete",
                ("cargo", "mutants") => "cargo-mutants",
                ("cargo", "nextest") => "cargo-nextest",
                ("cargo", "kani") | ("--", "kani") => "kani",
                (_, "miri") => "miri",
                ("node", _) => "node",
                _ => continue,
            };
            needs.insert(need);
        }
    }
    if step.needs_probe("chrome-for-testing")
        || step
            .lines
            .iter()
            .chain(std::iter::once(&step.command))
            .flatten()
            .any(|word| word == "chrome-for-testing" || word.contains("ACACIA_CHROME_FOR_TESTING_PATH"))
    {
        needs.insert("chrome-for-testing");
    }
    needs
}

#[test]
fn every_step_declares_the_tools_its_own_commands_invoke() {
    let mut missing = Vec::new();
    for step in live_catalog_steps() {
        for need in invoked_needs(&step) {
            if !step.needs.iter().any(|declared| declared == need) {
                missing.push(format!("{} needs {need}", step.id));
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn rows_inherit_their_recipes_needs() {
    let steps = live_catalog_steps();
    let features = steps
        .iter()
        .filter(|step| step.id.starts_with("feature-coverage."))
        .collect::<Vec<_>>();
    assert!(!features.is_empty());
    assert!(
        features
            .iter()
            .all(|step| step.needs.contains(&"cargo-hack".to_owned()))
    );
}
