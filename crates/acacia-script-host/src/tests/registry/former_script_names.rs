// ---- Former script names (`#[script(formerly_named(..))]`) -----------------

/// An update-only Mover record for `name` that lists `former_names`.
fn renamed_record(name: &'static str, former_names: &'static [&'static str]) -> ScriptRecord {
    ScriptRecord {
        former_names,
        ..mover_record(name)
    }
}

fn claimed_former_name(script: &str, former: &str) -> RegistryError {
    RegistryError::ClaimedFormerName {
        script: script.to_owned(),
        former: former.to_owned(),
    }
}

#[test]
fn a_renamed_script_resolves_its_former_names_and_drops_its_own() {
    let mut registry = NativeScriptRegistry::new();
    registry
        .register_records(
            &[renamed_record(
                "test_game::Walker",
                &["test_game::Mover", "test_game::Walker", "old_game::Mover"],
            )],
            None,
        )
        .unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Walker"))
        .unwrap();
    assert_eq!(entry.former_names(), ["test_game::Mover", "old_game::Mover"]);

    let references = registry.script_reference_fields().unwrap();
    assert_eq!(
        references.current_script_name("test_game::Mover"),
        Some("test_game::Walker")
    );
    assert_eq!(
        references.current_script_name("old_game::Mover"),
        Some("test_game::Walker")
    );
    assert_eq!(references.current_script_name("test_game::Walker"), None);
}

#[test]
fn a_former_name_another_rust_script_has_is_rejected() {
    let mut registry = NativeScriptRegistry::new();
    let err = registry
        .register_records(
            &[
                renamed_record("test_game::Walker", &["test_game::Mover"]),
                mover_record("test_game::Mover"),
            ],
            None,
        )
        .unwrap_err();
    assert_eq!(err, claimed_former_name("test_game::Walker", "test_game::Mover"));
    assert!(registry.is_empty());
    assert_eq!(
        err.to_string(),
        "Rust script `test_game::Walker` gives the former name `test_game::Mover`, which \
         another script already has or claims"
    );

    registry
        .register_records(&[mover_record("test_game::Mover")], None)
        .unwrap();
    let err = registry
        .register_records(
            &[renamed_record("test_game::Walker", &["test_game::Mover"])],
            None,
        )
        .unwrap_err();
    assert_eq!(err, claimed_former_name("test_game::Walker", "test_game::Mover"));
    assert_eq!(registry.len(), 1, "the registered script survives");
}

#[test]
fn a_former_name_two_rust_scripts_claim_is_rejected() {
    let mut registry = NativeScriptRegistry::new();
    let err = registry
        .register_records(
            &[
                renamed_record("test_game::Walker", &["test_game::Mover"]),
                renamed_record("test_game::Runner", &["test_game::Mover"]),
            ],
            None,
        )
        .unwrap_err();
    assert_eq!(err, claimed_former_name("test_game::Walker", "test_game::Mover"));
    assert!(registry.is_empty());

    registry
        .register_records(
            &[renamed_record("test_game::Runner", &["test_game::Mover"])],
            None,
        )
        .unwrap();
    let err = registry
        .register_records(
            &[renamed_record("test_game::Walker", &["test_game::Mover"])],
            None,
        )
        .unwrap_err();
    assert_eq!(err, claimed_former_name("test_game::Walker", "test_game::Mover"));
}

#[test]
fn a_former_name_a_foreign_script_claims_is_rejected() {
    let mut foreign = ForeignClaimTable::new();
    foreign.insert(
        ScriptTypeId::from_name("test_game::Mover"),
        ForeignClaim {
            name: "test_game::Mover".to_owned(),
            language: "C#",
        },
    );
    let mut registry = NativeScriptRegistry::new();
    let err = registry
        .register_records(
            &[renamed_record("test_game::Walker", &["test_game::Mover"])],
            Some(&foreign),
        )
        .unwrap_err();
    assert_eq!(err, claimed_former_name("test_game::Walker", "test_game::Mover"));
    assert!(registry.is_empty());
}

#[test]
fn a_former_name_that_is_not_a_rust_script_name_or_is_repeated_is_rejected() {
    for (former_names, problem) in [
        (&["Mover"][..], "`Mover`, which is not a `<crate>::<Type>` name"),
        (&[""][..], "``, which is not a `<crate>::<Type>` name"),
        (&["Game.Mover"][..], "`Game.Mover`, which is not a `<crate>::<Type>` name"),
        (
            &["test_game::Mover", "test_game::Mover"][..],
            "lists the former name `test_game::Mover` twice",
        ),
    ] {
        let mut registry = NativeScriptRegistry::new();
        let err = registry
            .register_records(&[renamed_record("test_game::Walker", former_names)], None)
            .unwrap_err();
        let RegistryError::MalformedManifest { reason } = &err else {
            panic!("{former_names:?}: {err:?}");
        };
        assert!(
            reason.starts_with("script `test_game::Walker`") && reason.contains(problem),
            "{reason}"
        );
        assert!(registry.is_empty());
    }
}
