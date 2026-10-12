use super::*;

fn parse(source: &str, features: &[&str]) -> Result<Option<FeaturePredicate>, String> {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("target.rs");
    std::fs::write(&path, source).unwrap();
    FeaturePredicate::load(
        &path,
        &features
            .iter()
            .map(|feature| (*feature).to_owned())
            .collect(),
    )
    .map(|gate| gate.predicate)
}

/// The gated modules of the root `source`, written beside `files`; an error
/// names the temporary directory `<dir>`.
fn gated_modules(
    source: &str,
    files: &[(&str, &str)],
    features: &[&str],
) -> Result<BTreeMap<String, GatedModule>, String> {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("target.rs");
    std::fs::write(&path, source).unwrap();
    for (file, contents) in files {
        let file = directory.path().join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, contents).unwrap();
    }
    FeaturePredicate::load_module_gates(
        &path,
        &features
            .iter()
            .map(|feature| (*feature).to_owned())
            .collect(),
    )
    .map_err(|error| error.replace(&directory.path().display().to_string(), "<dir>"))
}

/// The canonical gates of [`gated_modules`].
fn module_gates(
    source: &str,
    files: &[(&str, &str)],
    features: &[&str],
) -> Result<BTreeMap<String, String>, String> {
    gated_modules(source, files, features).map(|gates| {
        gates
            .into_iter()
            .map(|(name, module)| (name, module.predicate.canonical()))
            .collect()
    })
}

/// The tests of the module `gated` of `source`, each as its name, canonical
/// nested gate and whether it is ignored.
fn gated_tests(
    source: &str,
    files: &[(&str, &str)],
) -> Result<Vec<(String, Option<String>, bool)>, String> {
    let mut modules = gated_modules(source, files, &["fbx", "mesh", "obj"])?;
    Ok(modules
        .remove("gated")
        .expect("module `gated`")
        .tests
        .into_iter()
        .map(|test| {
            let gate = test.gate.map(|gate| gate.canonical());
            (test.name, gate, test.ignored)
        })
        .collect())
}

#[test]
fn feature_predicates_normalize_and_match_inverse_configurations() {
    let predicate = parse(
        r#"#![cfg(all(feature = "physics-2d", not(feature = "render")))]"#,
        &["render", "physics-2d"],
    )
    .unwrap()
    .unwrap();
    assert_eq!(predicate.canonical(), "all(+physics-2d,-render)");
    assert!(predicate.matches(&BTreeSet::from(["physics-2d".to_owned()])));
    assert!(!predicate.matches(&BTreeSet::from([
        "physics-2d".to_owned(),
        "render".to_owned(),
    ])));
}

#[test]
fn platform_conjunctions_keep_only_the_feature_axis() {
    let predicate = parse(
        r#"#![cfg(all(unix, target_arch = "aarch64", feature = "native"))]"#,
        &["native"],
    )
    .unwrap()
    .unwrap();
    assert_eq!(predicate.canonical(), "+native");
    assert!(predicate.matches(&BTreeSet::from(["native".to_owned()])));
    assert!(parse(r#"#![cfg(all(unix, target_os = "linux"))]"#, &[])
        .unwrap()
        .is_none());
}

#[test]
fn mixed_feature_and_platform_disjunctions_fail_closed() {
    let error = parse(
        r#"#![cfg(any(feature = "portable", target_os = "linux"))]"#,
        &["portable"],
    )
    .unwrap_err();
    assert!(error.contains("cannot be projected honestly"), "{error}");
}

#[test]
fn undeclared_features_fail_inventory_construction() {
    let error = parse(r#"#![cfg(feature = "missing")]"#, &[]).unwrap_err();
    assert!(error.contains("undeclared package features"), "{error}");
    assert!(error.contains("missing"), "{error}");
}

#[test]
fn required_features_imply_only_open_world_truths() {
    let required = BTreeSet::from(["compute".to_owned(), "authoring".to_owned()]);
    let compute = FeaturePredicate::Feature("compute".to_owned());
    assert!(compute.is_implied_by_required_features(&required));

    let inverse = FeaturePredicate::Not(Box::new(FeaturePredicate::Feature("render".to_owned())));
    assert!(
        !inverse.is_implied_by_required_features(&required),
        "absence from Cargo required-features does not guarantee a feature is disabled"
    );

    let disjunction = FeaturePredicate::Any(vec![
        FeaturePredicate::Feature("compute".to_owned()),
        FeaturePredicate::Feature("fallback".to_owned()),
    ]);
    assert!(disjunction.is_implied_by_required_features(&required));
}

#[test]
fn constant_cfg_forms_are_handled_without_inventing_a_feature_gate() {
    assert!(parse("#![cfg(all())]", &[]).unwrap().is_none());
    assert!(parse("#![cfg(not(any()))]", &[]).unwrap().is_none());
    let error = parse("#![cfg(any())]", &[]).unwrap_err();
    assert!(error.contains("always false"), "{error}");
}

#[test]
fn multiple_crate_cfg_attributes_are_conjoined() {
    let predicate = parse(
        "#![cfg(feature = \"mesh\")]\n#![cfg(not(feature = \"animation\"))]",
        &["animation", "mesh"],
    )
    .unwrap()
    .unwrap();
    assert_eq!(predicate.canonical(), "all(+mesh,-animation)");
}

#[test]
fn cfg_attr_that_can_introduce_a_cfg_gate_fails_closed() {
    let error = parse(
        "#![cfg_attr(feature = \"dynamic\", cfg(feature = \"mesh\"))]",
        &["dynamic", "mesh"],
    )
    .unwrap_err();
    assert!(error.contains("introduces `cfg` is not modeled"), "{error}");
    assert!(parse(
        "#![cfg_attr(feature = \"dynamic\", allow(dead_code))]",
        &["dynamic"],
    )
    .unwrap()
    .is_none());
}

#[test]
fn module_gates_project_the_outer_cfgs_of_top_level_mod_items() {
    let gates = module_gates(
        r#"
mod ungated;
#[cfg(feature = "mesh")]
mod gated;
#[cfg(all(feature = "mesh", not(feature = "animation"), any(feature = "obj", feature = "fbx")))]
mod composite {}
#[cfg(feature = "mesh")]
#[cfg(not(feature = "animation"))]
mod stacked {}
#[cfg(all(unix, feature = "obj"))]
mod platform_and_feature {}
#[cfg(unix)]
mod platform_only {}
#[cfg(all())]
mod always {}
"#,
        &[
            ("ungated.rs", ""),
            ("gated.rs", "#[cfg(feature = \"obj\")]\nmod nested {}\n"),
        ],
        &["animation", "fbx", "mesh", "obj"],
    )
    .unwrap();
    assert_eq!(
        gates,
        BTreeMap::from([
            (
                "composite".to_owned(),
                "all(+mesh,-animation,any(+fbx,+obj))".to_owned()
            ),
            ("gated".to_owned(), "+mesh".to_owned()),
            ("platform_and_feature".to_owned(), "+obj".to_owned()),
            ("stacked".to_owned(), "all(+mesh,-animation)".to_owned()),
        ])
    );
}

#[test]
fn module_gates_reject_what_the_projection_cannot_model() {
    for (source, features, expected) in [
        (
            "#[cfg(any())]\nmod never {}",
            &[][..],
            "Cargo target source <dir>/target.rs has a module `never` `cfg` predicate that is always false",
        ),
        (
            "#[cfg(feature = \"missing\")]\nmod gated {}",
            &[],
            "Cargo target source <dir>/target.rs module `gated` references undeclared package features [\"missing\"]",
        ),
        (
            "#[cfg_attr(feature = \"dynamic\", cfg(feature = \"mesh\"))]\nmod gated {}",
            &["dynamic", "mesh"],
            "parse Cargo target source <dir>/target.rs: module `gated` `cfg_attr` that introduces `cfg` is not modeled",
        ),
        (
            "mod inline {\n    #![cfg(feature = \"mesh\")]\n}",
            &["mesh"],
            "parse Cargo target source <dir>/target.rs: module `inline` inner `cfg` is not modeled; gate the `mod` item instead",
        ),
        (
            "#[cfg(feature = \"mesh\")]\nmod twice {}\n#[cfg(not(feature = \"mesh\"))]\nmod twice {}",
            &["mesh"],
            "Cargo target source <dir>/target.rs declares module `twice` more than once",
        ),
    ] {
        assert_eq!(module_gates(source, &[], features).unwrap_err(), expected);
    }
    assert_eq!(
        module_gates(
            "#[cfg_attr(feature = \"dynamic\", allow(dead_code))]\nmod allowed {}",
            &[],
            &["dynamic"],
        ),
        Ok(BTreeMap::new())
    );
}

#[test]
fn module_gates_reject_an_inner_cfg_in_the_module_file_rustc_reads() {
    let inner = "#![cfg(feature = \"mesh\")]\n";
    for (source, files, expected) in [
        (
            "mod flat;",
            &[("flat.rs", inner)][..],
            "parse Cargo target source <dir>/flat.rs: module `flat` inner `cfg` is not modeled; gate the `mod` item instead",
        ),
        (
            "mod nested;",
            &[("nested/mod.rs", inner)],
            "parse Cargo target source <dir>/nested/mod.rs: module `nested` inner `cfg` is not modeled; gate the `mod` item instead",
        ),
        (
            "#[path = \"elsewhere/renamed.rs\"]\nmod moved;",
            &[("moved.rs", ""), ("elsewhere/renamed.rs", inner)],
            "parse Cargo target source <dir>/elsewhere/renamed.rs: module `moved` inner `cfg` is not modeled; gate the `mod` item instead",
        ),
        (
            "mod flat;",
            &[(
                "flat.rs",
                "#![cfg_attr(feature = \"dynamic\", cfg(feature = \"mesh\"))]\n",
            )],
            "parse Cargo target source <dir>/flat.rs: module `flat` inner `cfg_attr` that introduces `cfg` is not modeled",
        ),
    ] {
        assert_eq!(
            module_gates(source, files, &["dynamic", "mesh"]).unwrap_err(),
            expected
        );
    }
}

#[test]
fn module_tests_are_named_as_libtest_names_them_with_their_nested_gates() {
    let tests = gated_tests(
        r#"
#[cfg(feature = "mesh")]
mod gated {
    #[test]
    fn plain() {}
    #[test]
    #[ignore = "slow"]
    fn ignored() {}
    #[cfg(feature = "obj")]
    #[test]
    fn nested_gate() {}
    fn helper() {
        #[test]
        fn inside_a_body() {}
    }
    #[tokio::test]
    async fn runtime() {}
    #[cfg(feature = "fbx")]
    mod inner {
        #[cfg(not(feature = "obj"))]
        #[test]
        fn deep() {}
    }
    mod file;
    macro_rules! define { () => {}; }
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4))]
        #[test]
        #[ignore]
        fn generated(value in 0..4u8, other: u8) { assert!(value < 4); }
        fn helper_case(value in 0..4u8) {}
    }
    #[cfg(feature = "obj")]
    include!("parts.rs");
}
"#,
        &[
            (
                "gated/file.rs",
                "#![cfg(feature = \"obj\")]\n#[test]\nfn in_file() {}\n",
            ),
            ("parts.rs", "#[test]\nfn spliced() {}\n"),
        ],
    )
    .unwrap();
    let expected = [
        ("gated::plain", None, false),
        ("gated::ignored", None, true),
        ("gated::nested_gate", Some("+obj"), false),
        ("gated::runtime", None, false),
        ("gated::inner::deep", Some("all(+fbx,-obj)"), false),
        ("gated::file::in_file", Some("+obj"), false),
        ("gated::generated", None, true),
        ("gated::spliced", Some("+obj"), false),
    ]
    .map(|(name, gate, ignored)| (name.to_owned(), gate.map(str::to_owned), ignored));
    assert_eq!(tests, expected);
}

#[test]
fn module_tests_reject_what_the_walk_cannot_name() {
    for (body, expected) in [
        (
            "thread_local! { static VALUE: u8 = 0; }",
            "parse Cargo target source <dir>/target.rs: macro `thread_local!` in module `gated` may expand to tests or modules, which cannot be modeled",
        ),
        (
            "wrapped! { mod hidden; }",
            "parse Cargo target source <dir>/target.rs: macro `wrapped!` in module `gated` wraps an out-of-line module, which cannot be resolved",
        ),
        (
            "#[cfg_attr(feature = \"obj\", ignore)]\n#[test]\nfn maybe_ignored() {}",
            "parse Cargo target source <dir>/target.rs: function `gated::maybe_ignored` `cfg_attr` that sets `ignore` is not modeled",
        ),
        (
            "#[cfg_attr(all(), cfg_attr(feature = \"obj\", tokio::test))]\nasync fn maybe_test() {}",
            "parse Cargo target source <dir>/target.rs: function `gated::maybe_test` `cfg_attr` that sets `test` is not modeled",
        ),
        (
            "#[cfg_attr(feature = \"obj\", cfg(feature = \"fbx\"))]\n#[test]\nfn maybe_gated() {}",
            "parse Cargo target source <dir>/target.rs: function `gated::maybe_gated` `cfg_attr` that introduces `cfg` is not modeled",
        ),
        (
            "#[test_case(1)]\nfn generated(value: u8) {}",
            "parse Cargo target source <dir>/target.rs: function `gated::generated` attribute `test_case` may generate tests, which cannot be modeled",
        ),
        (
            "#[cfg_attr(feature = \"obj\", path = \"other.rs\")]\nmod moved;",
            "parse Cargo target source <dir>/target.rs: `mod moved` takes its path from cfg_attr, which cannot be resolved",
        ),
        (
            "mod missing;",
            "parse Cargo target source <dir>/target.rs: `mod missing;` resolves to neither of <dir>/gated/missing.rs and <dir>/gated/missing/mod.rs",
        ),
        (
            "#[cfg(feature = \"missing\")]\n#[test]\nfn undeclared() {}",
            "Cargo target source <dir>/target.rs module `gated` references undeclared package features [\"missing\"]",
        ),
    ] {
        let source = format!("#[cfg(feature = \"mesh\")]\nmod gated {{\n{body}\n}}\n");
        assert_eq!(gated_tests(&source, &[]).unwrap_err(), expected, "{body}");
    }
}
