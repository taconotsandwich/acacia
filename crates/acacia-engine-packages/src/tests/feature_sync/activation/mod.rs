use super::*;

#[test]
fn weak_forward_keeps_feature_escalation_on_an_existing_data_dependency() {
    let package_ids = catalog().iter().map(|spec| spec.id).collect();
    let manifest = CargoManifestInfo {
        features: BTreeMap::from([
            ("data".into(), vec!["dep:acacia-render2d".into()]),
            ("ffi".into(), vec!["acacia-render2d/render".into()]),
        ]),
        dependencies: BTreeMap::new(),
        build_dependencies: BTreeMap::new(),
        dev_dependencies: BTreeMap::new(),
    };
    assert_eq!(
        incremental_feature_dependencies(
            &manifest,
            &package_ids,
            "ffi",
            &BTreeSet::from(["data".into()]),
        ),
        BTreeSet::from(["acacia-render2d".into()]),
        "a new feature on an existing dependency still needs attribution",
    );
}

#[test]
fn weak_forward_attributes_new_edges_beyond_its_owners_data_features() {
    let package_ids = catalog().iter().map(|spec| spec.id).collect();
    let manifest = CargoManifestInfo {
        features: BTreeMap::from([
            ("data".into(), vec!["dep:acacia-render2d".into()]),
            (
                "physics".into(),
                vec!["data".into(), "dep:acacia-physics2d".into()],
            ),
            (
                "ffi".into(),
                vec!["data".into(), "dep:acacia-render".into()],
            ),
        ]),
        dependencies: BTreeMap::new(),
        build_dependencies: BTreeMap::new(),
        dev_dependencies: BTreeMap::new(),
    };
    assert_eq!(
        incremental_feature_dependencies(
            &manifest,
            &package_ids,
            "physics",
            &BTreeSet::from(["data".into()]),
        ),
        BTreeSet::from(["acacia-physics2d".into()]),
    );
    assert_eq!(
        incremental_feature_dependencies(
            &manifest,
            &package_ids,
            "ffi",
            &BTreeSet::from(["data".into(), "ffi".into()]),
        ),
        BTreeSet::from(["acacia-render".into()]),
        "the forwarded feature cannot hide its own new render dependency",
    );
}

fn unconditional(
    path: Option<&str>,
    default_features: bool,
    features: &[&str],
) -> CargoDependencyInfo {
    CargoDependencyInfo {
        optional: false,
        default_features,
        path: path.map(PathBuf::from),
        features: features.iter().map(|feature| (*feature).into()).collect(),
    }
}

#[test]
fn an_editor_crate_reaches_the_editor_package_and_nothing_further() {
    let owners = crate_ownership_map();
    let workspace = crate::cargo_workspace::CargoWorkspace::fixture("", &[]).unwrap();
    let dependencies = BTreeMap::from([
        ("acacia-editor".into(), unconditional(None, false, &[])),
        ("acacia-ui-style".into(), unconditional(None, true, &[])),
    ]);
    assert_eq!(
        crate_ownership_mismatches(
            &workspace,
            "acacia-audio-session-editor",
            "dependencies",
            &dependencies,
            &owners
        ),
        Vec::<String>::new(),
        "an editor crate only ever links beside the editor package",
    );
    assert_eq!(
        crate_ownership_mismatches(
            &workspace,
            "acacia-audio",
            "dependencies",
            &dependencies,
            &owners
        )
        .len(),
        2,
        "a runtime crate of the same package does not",
    );

    let graph = BTreeMap::from([("acacia-graph".into(), unconditional(None, true, &[]))]);
    assert_eq!(
        crate_ownership_mismatches(
            &workspace,
            "acacia-audio-session-editor",
            "dependencies",
            &graph,
            &owners
        )
        .len(),
        1,
        "another feature package stays out of an editor crate's reach",
    );
}

#[test]
fn an_unconditional_edge_brings_in_what_its_features_switch_on() {
    let package_ids = catalog().iter().map(|spec| spec.id).collect();
    let editor = PathBuf::from("acacia-editor/Cargo.toml");
    let targets = BTreeMap::from([(
        editor.clone(),
        CargoManifestInfo {
            features: BTreeMap::from([
                ("default".into(), vec!["editor-package-acacia-graph".into()]),
                (
                    "editor-package-acacia-graph".into(),
                    vec!["dep:acacia-graph".into()],
                ),
                (
                    "editor-package-acacia-timeline".into(),
                    vec![
                        "editor-package-acacia-animation3d".into(),
                        "acacia-editor-manifest/editor-package-acacia-timeline".into(),
                    ],
                ),
                (
                    "editor-package-acacia-animation3d".into(),
                    vec!["dep:acacia-animation3d".into()],
                ),
            ]),
            dependencies: BTreeMap::new(),
            build_dependencies: BTreeMap::new(),
            dev_dependencies: BTreeMap::new(),
        },
    )]);
    let consumer = |default_features| CargoManifestInfo {
        features: BTreeMap::new(),
        dependencies: BTreeMap::from([(
            "acacia-editor".into(),
            unconditional(
                editor.to_str(),
                default_features,
                &["editor-package-acacia-timeline"],
            ),
        )]),
        build_dependencies: BTreeMap::new(),
        dev_dependencies: BTreeMap::new(),
    };

    assert_eq!(
        edge_feature_engine_dependencies(&consumer(false), &targets, &package_ids),
        BTreeSet::from(["acacia-animation3d".into(), "acacia-editor-manifest".into()]),
    );
    assert_eq!(
        edge_feature_engine_dependencies(&consumer(true), &targets, &package_ids),
        BTreeSet::from([
            "acacia-animation3d".into(),
            "acacia-graph".into(),
            "acacia-editor-manifest".into(),
        ]),
        "an edge that keeps its target's defaults brings those in too",
    );
}

#[test]
fn only_a_strong_forward_to_an_optional_dependency_turns_it_on() {
    let always = unconditional(None, true, &[]);
    let optional = CargoDependencyInfo {
        optional: true,
        ..unconditional(None, true, &[])
    };
    assert!(forward_activates(false, &optional));
    assert!(!forward_activates(true, &optional), "a weak forward waits");
    assert!(
        !forward_activates(false, &always),
        "a dependency the crate always has is on already"
    );
}
