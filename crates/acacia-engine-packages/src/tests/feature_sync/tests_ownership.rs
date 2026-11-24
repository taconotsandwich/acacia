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
        &no_members(),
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
        &no_members(),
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
        &no_members(),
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

/// A workspace that resolves no edge, so each edge is held by its key.
fn no_members() -> crate::cargo_workspace::CargoWorkspace {
    crate::cargo_workspace::CargoWorkspace::fixture("", &[]).unwrap()
}

#[test]
fn crate_ownership_holds_a_renamed_edge_by_the_crate_it_names() {
    let owners = BTreeMap::from([
        ("acacia-fake-leaf", vec!["acacia-rendering3d"]),
        ("acacia-fake-unreachable", vec!["acacia-audio"]),
    ]);
    let workspace = crate::cargo_workspace::CargoWorkspace::fixture(
        "",
        &[
            (
                "acacia-fake-leaf",
                "[dependencies]\nsound = { package = \"acacia-fake-unreachable\", path = \"../acacia-fake-unreachable\" }\n",
            ),
            ("acacia-fake-unreachable", ""),
        ],
    )
    .unwrap();
    let (_, leaf) = workspace
        .member_at(Path::new("/fixture/crates/acacia-fake-leaf/Cargo.toml"))
        .unwrap();
    assert_eq!(
        crate_ownership_mismatches(
            &workspace,
            "acacia-fake-leaf",
            "dependencies",
            &leaf.dependencies,
            &owners,
        ),
        vec![
            "acacia-fake-leaf [dependencies] links acacia-fake-unreachable (owned by acacia-audio) \
             unconditionally, but acacia-fake-leaf (owned by acacia-rendering3d) reaches only its \
             packages and their requirements: take acacia-fake-unreachable through an optional \
             dependency behind a package feature, or move the code that needs it into a crate \
             whose package reaches it"
                .to_owned()
        ],
    );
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
        crate_ownership_mismatches(&no_members(), "acacia-fake-tool", "dependencies", &required, &owners),
        Vec::<String>::new(),
        "the required package is in every build",
    );

    let optional_package = BTreeMap::from([("acacia-fake-render".to_string(), hard_edge())]);
    let mismatches = crate_ownership_mismatches(
        &no_members(),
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
        crate_ownership_mismatches(&no_members(), "acacia-fake-tool", "dependencies", &feature, &owners),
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
        &no_members(),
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

/// A tool in no package, a neutral host whose `sound` feature (on by
/// default) links a crate of the audio package, and that crate.
fn sound_workspace(tool_edge: &str) -> crate::cargo_workspace::CargoWorkspace {
    crate::cargo_workspace::CargoWorkspace::fixture(
        "",
        &[
            (
                "acacia-fake-tool",
                &format!("[dependencies]\nacacia-fake-host = {{ path = \"../acacia-fake-host\"{tool_edge} }}\n"),
            ),
            (
                "acacia-fake-host",
                "[features]\ndefault = [\"sound\"]\nsound = [\"dep:acacia-fake-sound\"]\n\
                 [dependencies]\nacacia-fake-sound = { path = \"../acacia-fake-sound\", optional = true }\n",
            ),
            ("acacia-fake-sound", ""),
        ],
    )
    .unwrap()
}

fn tool_edge_leaks(tool_edge: &str) -> Vec<String> {
    let owners = BTreeMap::from([("acacia-fake-sound", vec!["acacia-audio"])]);
    let workspace = sound_workspace(tool_edge);
    let (_, tool) = workspace
        .member_at(Path::new("/fixture/crates/acacia-fake-tool/Cargo.toml"))
        .unwrap();
    FeatureLeaks::new(&workspace, &owners)
        .edge_mismatches("acacia-fake-tool", "dependencies", &tool.dependencies)
        .unwrap()
}

#[test]
fn an_edge_that_keeps_package_defaults_on_is_held_to_the_reach() {
    // The host itself is neutral, so the edge is legal; its defaults are
    // not: they build the audio package into every build of the tool.
    let mismatches = tool_edge_leaks("");
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert!(
        mismatches[0].starts_with(
            "acacia-fake-tool [dependencies] takes acacia-fake-host with its default features, \
             which turn on packages beyond acacia-fake-tool's reach: acacia-audio (acacia-fake-sound)"
        ),
        "{mismatches:?}"
    );

    assert_eq!(
        tool_edge_leaks(", default-features = false"),
        Vec::<String>::new(),
        "with defaults off the edge builds no package",
    );

    let named = tool_edge_leaks(", default-features = false, features = [\"sound\"]");
    assert_eq!(named.len(), 1, "{named:?}");
    assert!(
        named[0].contains("takes acacia-fake-host with sound,"),
        "naming the feature on the edge selects the package just the same: {named:?}"
    );
}

#[test]
fn a_crates_own_defaults_are_held_to_its_reach() {
    let workspace = sound_workspace("");
    let leaks = |host_owner: &'static str| {
        let owners = BTreeMap::from([
            ("acacia-fake-host", vec![host_owner]),
            ("acacia-fake-sound", vec!["acacia-audio"]),
        ]);
        FeatureLeaks::new(&workspace, &owners)
            .own_default_mismatches("acacia-fake-host")
            .unwrap()
    };

    let mismatches = leaks("acacia-rendering");
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert!(
        mismatches[0].starts_with(
            "acacia-fake-host's default features turn on packages beyond its reach: \
             acacia-audio (acacia-fake-sound)"
        ),
        "{mismatches:?}"
    );
    assert_eq!(
        leaks("acacia-audio"),
        Vec::<String>::new(),
        "a default within the crate's own package is fine",
    );
}
