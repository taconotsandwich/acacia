#[test]
fn crate_ownership_closure_allows_edges_within_reach() {
    // acacia-rendering3d requires acacia-rendering, so a crate owned by
    // render3d may unconditionally depend on a crate owned by render,
    // on an unowned crate, and (weakly) on a crate owned by an
    // unrelated package.
    let owners = BTreeMap::from([
        ("acacia-fake-leaf", vec!["acacia-rendering3d"]),
        ("acacia-fake-base", vec!["acacia-rendering"]),
    ]);
    let dependencies = BTreeMap::from([
        (
            "acacia-fake-base".to_string(),
            CargoDependencyInfo {
                optional: false,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        ),
        (
            "acacia-fake-unowned".to_string(),
            CargoDependencyInfo {
                optional: false,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        ),
        (
            "acacia-audio".to_string(),
            CargoDependencyInfo {
                optional: true,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        ),
    ]);

    let mismatches = crate_ownership_mismatches(
        "acacia-fake-leaf",
        "dependencies",
        &dependencies,
        &owners,
    );

    assert!(
        mismatches.is_empty(),
        "expected no mismatches: {mismatches:?}"
    );
}

#[test]
fn crate_ownership_closure_flags_unconditional_edges_outside_reach() {
    // acacia-audio requires only acacia-core, so it never reaches
    // render3d: an unconditional dependency from a render3d-owned crate
    // onto an audio-owned crate must be flagged.
    let owners = BTreeMap::from([
        ("acacia-fake-leaf", vec!["acacia-rendering3d"]),
        ("acacia-fake-unreachable", vec!["acacia-audio"]),
    ]);
    let dependencies = BTreeMap::from([(
        "acacia-fake-unreachable".to_string(),
        CargoDependencyInfo {
            optional: false,
            default_features: true,
            path: None,
            features: Vec::new(),
        },
    )]);

    let mismatches = crate_ownership_mismatches(
        "acacia-fake-leaf",
        "dependencies",
        &dependencies,
        &owners,
    );

    assert_eq!(
        mismatches.len(),
        1,
        "expected exactly one mismatch: {mismatches:?}"
    );
    assert!(mismatches[0].contains("acacia-fake-unreachable"));
}

#[test]
fn crate_ownership_closure_allows_shared_crate_via_any_co_owner() {
    // A crate co-owned by two packages (an ALLOWED_SHARED_CRATES entry)
    // satisfies closure through whichever co-owner the dependent's
    // owner can reach, even if the other co-owner is unrelated.
    let owners = BTreeMap::from([
        ("acacia-fake-leaf", vec!["acacia-rendering2d"]),
        (
            "acacia-fake-shared",
            vec!["acacia-audio", "acacia-rendering2d"],
        ),
    ]);
    let dependencies = BTreeMap::from([(
        "acacia-fake-shared".to_string(),
        CargoDependencyInfo {
            optional: false,
            default_features: true,
            path: None,
            features: Vec::new(),
        },
    )]);

    let mismatches = crate_ownership_mismatches(
        "acacia-fake-leaf",
        "dependencies",
        &dependencies,
        &owners,
    );

    assert!(
        mismatches.is_empty(),
        "shared-crate co-ownership should satisfy closure: {mismatches:?}"
    );
}

fn hard_edge() -> CargoDependencyInfo {
    CargoDependencyInfo {
        optional: false,
        default_features: true,
        path: None,
        features: Vec::new(),
    }
}

#[test]
fn crate_ownership_holds_a_crate_in_no_package_to_the_required_packages() {
    // A tool or test crate no package owns is built whatever the package
    // selection, so a hard edge from it onto an optional package's crate
    // would build that package into every selection.
    let owners = BTreeMap::from([
        ("acacia-fake-core", vec!["acacia-core"]),
        ("acacia-fake-render", vec!["acacia-rendering"]),
    ]);
    let required = BTreeMap::from([("acacia-fake-core".to_string(), hard_edge())]);
    assert_eq!(
        crate_ownership_mismatches("acacia-fake-tool", "dependencies", &required, &owners),
        Vec::<String>::new(),
        "the required package is in every build",
    );

    let optional_package = BTreeMap::from([("acacia-fake-render".to_string(), hard_edge())]);
    let mismatches = crate_ownership_mismatches(
        "acacia-fake-tool",
        "dependencies",
        &optional_package,
        &owners,
    );
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert!(
        mismatches[0].contains("acacia-fake-tool belongs to no package"),
        "{mismatches:?}"
    );

    let mut feature = hard_edge();
    feature.optional = true;
    let feature = BTreeMap::from([("acacia-fake-render".to_string(), feature)]);
    assert_eq!(
        crate_ownership_mismatches("acacia-fake-tool", "dependencies", &feature, &owners),
        Vec::<String>::new(),
        "an optional dependency is a feature, not ownership",
    );
}

#[test]
fn crate_ownership_holds_dev_dependencies_to_the_same_reach() {
    // Dev-dependencies cannot be optional and build into every test of the
    // crate, so a test needing another package is held like a normal edge.
    let owners = BTreeMap::from([
        ("acacia-fake-sound", vec!["acacia-audio"]),
        ("acacia-fake-render", vec!["acacia-rendering"]),
    ]);
    let dependencies = BTreeMap::from([("acacia-fake-render".to_string(), hard_edge())]);
    let mismatches = crate_ownership_mismatches(
        "acacia-fake-sound",
        "dev-dependencies",
        &dependencies,
        &owners,
    );
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert!(
        mismatches[0].starts_with("acacia-fake-sound [dev-dependencies] links acacia-fake-render"),
        "{mismatches:?}"
    );
}
