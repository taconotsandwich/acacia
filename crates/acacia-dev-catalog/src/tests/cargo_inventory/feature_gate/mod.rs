use acacia_module_files::ModuleDeclareError;

use super::*;

fn parse(source: &str, features: &[&str]) -> Result<Option<FeaturePredicate>, CargoInventoryError> {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("target.rs");
    std::fs::write(&path, source).unwrap();
    FeaturePredicate::load(&path, &features.iter().map(|feature| (*feature).to_owned()).collect())
        .map(|gate| gate.predicate)
}

/// The gated modules of the root `source`, written beside `files`, and the
/// tests outside them.
fn load_modules(
    source: &str,
    files: &[(&str, &str)],
    features: &[&str],
) -> Result<(BTreeMap<String, GatedModule>, Vec<ModuleTest>), CargoInventoryError> {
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
        &features.iter().map(|feature| (*feature).to_owned()).collect(),
        &MacroLibraries::default(),
    )
}

/// The gated modules of [`load_modules`].
fn gated_modules(
    source: &str,
    files: &[(&str, &str)],
    features: &[&str],
) -> Result<BTreeMap<String, GatedModule>, CargoInventoryError> {
    load_modules(source, files, features).map(|(gated, _)| gated)
}

/// A test as its name, canonical nested gate and whether it is ignored.
fn described(test: ModuleTest) -> (String, Option<String>, bool) {
    let gate = test.gate.map(|gate| gate.canonical());
    (test.name, gate, test.ignored)
}

/// The canonical gates of [`gated_modules`].
fn module_gates(
    source: &str,
    files: &[(&str, &str)],
    features: &[&str],
) -> Result<BTreeMap<String, String>, CargoInventoryError> {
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
) -> Result<Vec<(String, Option<String>, bool)>, CargoInventoryError> {
    let mut modules = gated_modules(source, files, &["fbx", "mesh", "obj"])?;
    Ok(modules
        .remove("gated")
        .expect("module `gated`")
        .tests
        .into_iter()
        .map(described)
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
    assert!(!predicate.matches(&BTreeSet::from(["physics-2d".to_owned(), "render".to_owned(),])));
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
    assert!(
        parse(r#"#![cfg(all(unix, target_os = "linux"))]"#, &[])
            .unwrap()
            .is_none()
    );
}

#[test]
fn mixed_feature_and_platform_disjunctions_fail_closed() {
    let error = parse(
        r#"#![cfg(any(feature = "portable", target_os = "linux"))]"#,
        &["portable"],
    )
    .unwrap_err();
    assert!(
        matches!(
            &error,
            CargoInventoryError::SourceModel {
                source: SourceModelError::MixedAnyBranches { scope },
                ..
            } if scope == "crate-level"
        ),
        "{error:?}"
    );
    assert!(std::error::Error::source(&error).is_some());
}

#[test]
fn undeclared_features_fail_inventory_construction() {
    let error = parse(r#"#![cfg(feature = "missing")]"#, &[]).unwrap_err();
    assert!(
        matches!(
            &error,
            CargoInventoryError::UndeclaredFeatures { scope: None, features, .. } if features == &["missing"]
        ),
        "{error}"
    );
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
    assert!(
        matches!(&error, CargoInventoryError::AlwaysFalseCfg { scope, .. } if scope == "crate-level"),
        "{error}"
    );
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
    assert!(
        matches!(
            &error,
            CargoInventoryError::SourceModel {
                source: SourceModelError::CfgAttrIntroducesCfg { scope },
                ..
            } if scope == "crate-level"
        ),
        "{error:?}"
    );
    assert!(std::error::Error::source(&error).is_some());
    assert!(
        parse("#![cfg_attr(feature = \"dynamic\", allow(dead_code))]", &["dynamic"],)
            .unwrap()
            .is_none()
    );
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
#[r#cfg(r#all(r#feature = "obj", r#not(r#feature = "fbx")))]
mod raw {}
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
            ("raw".to_owned(), "all(+obj,-fbx)".to_owned()),
            ("stacked".to_owned(), "all(+mesh,-animation)".to_owned()),
        ])
    );
}

#[test]
fn module_gates_reject_what_the_projection_cannot_model() {
    let always_false = module_gates("#[cfg(any())]\nmod never {}", &[], &[]).unwrap_err();
    assert!(
        matches!(
            &always_false,
            CargoInventoryError::AlwaysFalseCfg { path, scope }
                if path.ends_with("target.rs") && scope == "module `never`"
        ),
        "{always_false:?}"
    );

    let undeclared = module_gates("#[cfg(feature = \"missing\")]\nmod gated {}", &[], &[]).unwrap_err();
    assert!(
        matches!(
            &undeclared,
            CargoInventoryError::UndeclaredFeatures { path, scope, features }
                if path.ends_with("target.rs")
                    && scope.as_deref() == Some("module `gated`")
                    && features == &["missing"]
        ),
        "{undeclared:?}"
    );

    let cfg_attr = module_gates(
        "#[cfg_attr(feature = \"dynamic\", cfg(feature = \"mesh\"))]\nmod gated {}",
        &[],
        &["dynamic", "mesh"],
    )
    .unwrap_err();
    assert!(
        matches!(
            &cfg_attr,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::CfgAttrIntroducesCfg { scope },
            } if path.ends_with("target.rs") && scope == "module `gated`"
        ),
        "{cfg_attr:?}"
    );

    let inner_cfg = module_gates("mod inline {\n    #![cfg(feature = \"mesh\")]\n}", &[], &["mesh"]).unwrap_err();
    assert!(
        matches!(
            &inner_cfg,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::InnerModuleCfg { module },
            } if path.ends_with("target.rs") && module == "inline"
        ),
        "{inner_cfg:?}"
    );

    let duplicate = module_gates(
        "#[cfg(feature = \"mesh\")]\nmod twice {}\n#[cfg(not(feature = \"mesh\"))]\nmod twice {}",
        &[],
        &["mesh"],
    )
    .unwrap_err();
    assert!(
        matches!(
            &duplicate,
            CargoInventoryError::DuplicateModule { path, module }
                if path.ends_with("target.rs") && module == "twice"
        ),
        "{duplicate:?}"
    );

    assert_eq!(
        module_gates(
            "#[cfg_attr(feature = \"dynamic\", allow(dead_code))]\nmod allowed {}",
            &[],
            &["dynamic"],
        )
        .unwrap(),
        BTreeMap::new()
    );
}

#[test]
fn module_gates_reject_an_inner_cfg_in_the_module_file_rustc_reads() {
    let inner = "#![cfg(feature = \"mesh\")]\n";
    for (source, files, expected_path, expected_module) in [
        ("mod flat;", &[("flat.rs", inner)][..], "flat.rs", "flat"),
        ("mod nested;", &[("nested/mod.rs", inner)], "nested/mod.rs", "nested"),
        (
            "#[path = \"elsewhere/renamed.rs\"]\nmod moved;",
            &[("moved.rs", ""), ("elsewhere/renamed.rs", inner)],
            "elsewhere/renamed.rs",
            "moved",
        ),
    ] {
        let error = module_gates(source, files, &["dynamic", "mesh"]).unwrap_err();
        assert!(
            matches!(
                &error,
                CargoInventoryError::SourceModel {
                    path,
                    source: SourceModelError::InnerModuleCfg { module },
                } if path.ends_with(expected_path) && module == expected_module
            ),
            "{error:?}"
        );
    }

    let cfg_attr = module_gates(
        "mod flat;",
        &[(
            "flat.rs",
            "#![cfg_attr(feature = \"dynamic\", cfg(feature = \"mesh\"))]\n",
        )],
        &["dynamic", "mesh"],
    )
    .unwrap_err();
    assert!(
        matches!(
            &cfg_attr,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::CfgAttrIntroducesCfg { scope },
            } if path.ends_with("flat.rs") && scope == "module `flat` inner"
        ),
        "{cfg_attr:?}"
    );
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
    #[r#cfg(r#feature = "obj")]
    #[r#test]
    #[r#ignore]
    fn raw() {}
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
        ("gated::raw", Some("+obj"), true),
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
    let reject = |body: &str| {
        let source = format!("#[cfg(feature = \"mesh\")]\nmod gated {{\n{body}\n}}\n");
        gated_tests(&source, &[]).unwrap_err()
    };

    let opaque = reject("opaque! { static VALUE: u8 = 0; }");
    assert!(
        matches!(
            &opaque,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::UnresolvedItemMacro { scope },
            } if path.ends_with("target.rs") && scope == "macro `opaque!` in module `gated`"
        ),
        "{opaque:?}"
    );

    let wrapped = reject("wrapped! { mod hidden; }");
    assert!(
        matches!(
            &wrapped,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::MacroWrapsHiddenWiring {
                    scope,
                    wiring: "an out-of-line module",
                },
            } if path.ends_with("target.rs") && scope == "macro `wrapped!` in module `gated`"
        ),
        "{wrapped:?}"
    );

    let maybe_ignored = reject("#[cfg_attr(feature = \"obj\", ignore)]\n#[test]\nfn maybe_ignored() {}");
    assert!(
        matches!(
            &maybe_ignored,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::CfgAttrSetsTestAttribute {
                    scope,
                    attribute: "ignore",
                },
            } if path.ends_with("target.rs") && scope == "function `gated::maybe_ignored`"
        ),
        "{maybe_ignored:?}"
    );

    let maybe_test = reject("#[cfg_attr(all(), cfg_attr(feature = \"obj\", tokio::test))]\nasync fn maybe_test() {}");
    assert!(
        matches!(
            &maybe_test,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::CfgAttrSetsTestAttribute {
                    scope,
                    attribute: "test",
                },
            } if path.ends_with("target.rs") && scope == "function `gated::maybe_test`"
        ),
        "{maybe_test:?}"
    );

    let maybe_gated = reject("#[cfg_attr(feature = \"obj\", cfg(feature = \"fbx\"))]\n#[test]\nfn maybe_gated() {}");
    assert!(
        matches!(
            &maybe_gated,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::CfgAttrIntroducesCfg { scope },
            } if path.ends_with("target.rs") && scope == "function `gated::maybe_gated`"
        ),
        "{maybe_gated:?}"
    );

    let generated = reject("#[test_case(1)]\nfn generated(value: u8) {}");
    assert!(
        matches!(
            &generated,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::TestGeneratorAttribute { scope, attribute },
            } if path.ends_with("target.rs")
                && scope == "function `gated::generated`"
                && attribute == "test_case"
        ),
        "{generated:?}"
    );

    let moved = reject("#[cfg_attr(feature = \"obj\", path = \"other.rs\")]\nmod moved;");
    assert!(
        matches!(
            &moved,
            CargoInventoryError::ModuleDeclare {
                path,
                source: ModuleDeclareError::ConditionalPath { name },
            } if path.ends_with("target.rs") && name == "moved"
        ),
        "{moved:?}"
    );

    let missing = reject("mod missing;");
    assert!(
        matches!(
            &missing,
            CargoInventoryError::ModuleDeclare {
                path,
                source: ModuleDeclareError::MissingFile { name, flat, nested },
            } if path.ends_with("target.rs")
                && name == "missing"
                && flat.ends_with("gated/missing.rs")
                && nested.ends_with("gated/missing/mod.rs")
        ),
        "{missing:?}"
    );

    let undeclared = reject("#[cfg(feature = \"missing\")]\n#[test]\nfn undeclared() {}");
    assert!(
        matches!(
            &undeclared,
            CargoInventoryError::UndeclaredFeatures { path, scope, features }
                if path.ends_with("target.rs")
                    && scope.as_deref() == Some("test `gated::undeclared`")
                    && features == &["missing"]
        ),
        "{undeclared:?}"
    );
}

#[test]
fn root_items_and_include_splices_are_walked_as_rustc_expands_them() {
    let (gated, ungated) = load_modules(
        r#"
#[test]
fn at_root() {}
#[cfg(feature = "obj")]
#[test]
fn gated_at_root() {}
mod plain {
    #[cfg(feature = "fbx")]
    #[test]
    fn nested() {}
}
#[cfg(feature = "mesh")]
include!("parts/items.rs");
include!("parts/more.rs");
"#,
        &[
            (
                "parts/items.rs",
                "#[test]\nfn spliced() {}\nmod sub;\n#[cfg(feature = \"obj\")]\nmod both {}\n",
            ),
            ("parts/sub.rs", "#[test]\nfn in_sub() {}\n"),
            ("parts/more.rs", "mod open {\n    #[test]\n    fn case() {}\n}\n"),
        ],
        &["fbx", "mesh", "obj"],
    )
    .unwrap();
    let gates = gated
        .iter()
        .map(|(name, module)| (name.as_str(), module.predicate.canonical()))
        .collect::<Vec<_>>();
    assert_eq!(
        gates,
        [("both", "all(+mesh,+obj)".to_owned()), ("sub", "+mesh".to_owned())]
    );
    assert_eq!(
        gated["sub"]
            .tests
            .iter()
            .map(|test| test.name.as_str())
            .collect::<Vec<_>>(),
        ["sub::in_sub"]
    );
    let expected = [
        ("at_root", None, false),
        ("gated_at_root", Some("+obj"), false),
        ("spliced", Some("+mesh"), false),
        ("plain::nested", Some("+fbx"), false),
        ("open::case", None, false),
    ]
    .map(|(name, gate, ignored)| (name.to_owned(), gate.map(str::to_owned), ignored));
    assert_eq!(ungated.into_iter().map(described).collect::<Vec<_>>(), expected);
}

#[test]
fn root_items_reject_what_the_walk_cannot_name() {
    let opaque_root = load_modules("opaque! { static VALUE: u8 = 0; }", &[], &["obj"]).unwrap_err();
    assert!(
        matches!(
            &opaque_root,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::UnresolvedItemMacro { scope },
            } if path.ends_with("target.rs") && scope == "macro `opaque!` in the crate root"
        ),
        "{opaque_root:?}"
    );

    let wrapped_include = load_modules(
        "include!(\"parts.rs\");",
        &[("parts.rs", "wrapped! { mod hidden; }")],
        &["obj"],
    )
    .unwrap_err();
    assert!(
        matches!(
            &wrapped_include,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::MacroWrapsHiddenWiring {
                    scope,
                    wiring: "an out-of-line module",
                },
            } if path.ends_with("parts.rs") && scope == "macro `wrapped!` in the crate root"
        ),
        "{wrapped_include:?}"
    );

    let opaque_plain =
        load_modules("mod plain {\n    opaque! { static VALUE: u8 = 0; }\n}", &[], &["obj"]).unwrap_err();
    assert!(
        matches!(
            &opaque_plain,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::UnresolvedItemMacro { scope },
            } if path.ends_with("target.rs") && scope == "macro `opaque!` in module `plain`"
        ),
        "{opaque_plain:?}"
    );

    let moved = load_modules(
        "#[cfg_attr(feature = \"obj\", path = \"other.rs\")]\nmod moved;",
        &[("moved.rs", ""), ("other.rs", "")],
        &["obj"],
    )
    .unwrap_err();
    assert!(
        matches!(
            &moved,
            CargoInventoryError::ModuleDeclare {
                path,
                source: ModuleDeclareError::ConditionalPath { name },
            } if path.ends_with("target.rs") && name == "moved"
        ),
        "{moved:?}"
    );

    let maybe_ignored = load_modules(
        "#[cfg_attr(feature = \"obj\", ignore)]\n#[test]\nfn maybe_ignored() {}",
        &[],
        &["obj"],
    )
    .unwrap_err();
    assert!(
        matches!(
            &maybe_ignored,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::CfgAttrSetsTestAttribute {
                    scope,
                    attribute: "ignore",
                },
            } if path.ends_with("target.rs") && scope == "function `maybe_ignored`"
        ),
        "{maybe_ignored:?}"
    );

    let undeclared_test = load_modules(
        "#[cfg(feature = \"missing\")]\n#[test]\nfn undeclared() {}",
        &[],
        &["obj"],
    )
    .unwrap_err();
    assert!(
        matches!(
            &undeclared_test,
            CargoInventoryError::UndeclaredFeatures { path, scope, features }
                if path.ends_with("target.rs")
                    && scope.as_deref() == Some("test `undeclared`")
                    && features == &["missing"]
        ),
        "{undeclared_test:?}"
    );

    let undeclared_splice = load_modules(
        "#[cfg(feature = \"missing\")]\ninclude!(\"parts.rs\");",
        &[("parts.rs", "mod spliced {}")],
        &["obj"],
    )
    .unwrap_err();
    assert!(
        matches!(
            &undeclared_splice,
            CargoInventoryError::UndeclaredFeatures { path, scope, features }
                if path.ends_with("target.rs")
                    && scope.as_deref() == Some("module `spliced`")
                    && features == &["missing"]
        ),
        "{undeclared_splice:?}"
    );
}

#[test]
fn source_modules_include_the_modules_an_include_splices() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("target.rs");
    std::fs::write(
        &path,
        "mod plain;\n#[cfg(feature = \"mesh\")]\ninclude!(\"parts.rs\");\n",
    )
    .unwrap();
    std::fs::write(
        directory.path().join("parts.rs"),
        "#[cfg(feature = \"obj\")]\nmod spliced;\n#[cfg(any(unix, feature = \"obj\"))]\nmod unprojectable;\n",
    )
    .unwrap();
    let features = BTreeSet::from(["mesh".to_owned(), "obj".to_owned()]);
    let modules = FeaturePredicate::load(&path, &features).unwrap().modules;
    let modules = modules
        .into_iter()
        .map(|(name, gate)| (name, gate.map(|gate| gate.canonical())))
        .collect::<Vec<_>>();
    assert_eq!(
        modules,
        [
            ("plain".to_owned(), None),
            ("spliced".to_owned(), Some("all(+mesh,+obj)".to_owned()))
        ]
    );
}
