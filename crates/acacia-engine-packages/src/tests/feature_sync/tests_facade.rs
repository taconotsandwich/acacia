/// Resolves the workspace crate manifest an entry crate token names, honoring
/// the two runtime-split dependency renames the facade mirrors literally
/// (`acacia-terrain-runtime` -> `acacia-terrain`,
/// `acacia-cloth-runtime` -> `acacia-cloth`).
fn facade_crate_manifest(root: &Path, crate_name: &str) -> PathBuf {
    let directory = match crate_name {
        "acacia-terrain-runtime" => "acacia-terrain",
        "acacia-cloth-runtime" => "acacia-cloth",
        other => other,
    };
    root.join("crates").join(directory).join("Cargo.toml")
}

#[test]
fn facade_projection_matches_expected_entries_for_sampled_packages() {
    let facade = CargoFeatureContext::Facade;
    let expectations: &[(&str, &[&str])] = &[
        // Every package requires acacia-core, whose facade feature is an empty
        // marker: the facade's core tier is an unconditional dependency.
        ("acacia-core", &[]),
        // Direct-requires feature names are prepended from the catalog
        // `requires` chain, exactly like the runtime projection.
        (
            "acacia-rendering2d",
            &[
                "acacia-rendering",
                "dep:acacia-render2d",
                "dep:acacia-rendering2d-script",
                "dimension-2d",
                "acacia-tween?/camera-2d",
                "acacia-ui?/rendering2d",
            ],
        ),
        (
            "acacia-animation2d",
            &["acacia-rendering2d", "dep:acacia-animation-core", "dep:acacia-animation2d"],
        ),
        (
            "acacia-rendering3d",
            &[
                "acacia-rendering",
                "acacia-post",
                "dep:acacia-light3d",
                "dep:acacia-line",
                "dep:acacia-material",
                "dep:acacia-mesh",
                "acacia-post/post3d",
                "dep:acacia-render3d",
                "dimension-3d",
                "acacia-animation3d?/runtime-render",
                "acacia-tween?/camera-3d",
                "acacia-tween?/material",
            ],
        ),
        // Navigation reaches its shared base through the base package and
        // links its dimension crate directly.
        (
            "acacia-navigation2d",
            &[
                "acacia-navigation",
                "dep:acacia-navigation2d",
                "dimension-2d",
                "acacia-tilemap?/navigation-2d",
            ],
        ),
        // http-server likewise reaches its crate only through scripting in the
        // runtime; the facade links it directly.
        ("acacia-http-server", &["acacia-core", "dep:acacia-http-server"]),
        // collections is the same shape as http.
        (
            "acacia-collections",
            &["acacia-core", "dep:acacia-collections"],
        ),
        (
            "acacia-particles2d",
            &[
                "acacia-rendering2d",
                "dep:acacia-vfx",
                "acacia-rendering",
                "dep:acacia-particles2d",
            ],
        ),
        // A pure aggregation package (no owned crate): its facade feature is
        // exactly the union of its requires' facade features.
        (
            "acacia-timeline",
            &["acacia-animation3d", "acacia-audio", "acacia-tweening"],
        ),
    ];

    for (id, expected) in expectations {
        let actual = generated_cargo_feature_entries_for_package(facade, id);
        assert_eq!(
            actual, *expected,
            "facade projection for {id} diverged; got {actual:?}"
        );
    }
}

#[test]
fn facade_entries_never_reference_scripting_host_internal_or_authoring() {
    for feature in generated_cargo_features_for_context(CargoFeatureContext::Facade) {
        for entry in &feature.entries {
            assert!(
                !entry.contains("acacia-script-cs"),
                "facade feature {} leaks the C# scripting host through {entry}",
                feature.name
            );
            assert!(
                !entry.starts_with("internal-"),
                "facade feature {} emits internal package feature {entry}",
                feature.name
            );
            assert!(
                !entry.contains("authoring"),
                "facade feature {} emits an authoring lane through {entry}",
                feature.name
            );
        }
    }
}

#[test]
fn facade_features_enable_required_package_facade_features() {
    // The generic requires validator now runs for the Facade context too (it
    // is registered in ENGINE_PACKAGE_FEATURE_CONTEXTS), but this focused check
    // keeps the same invariant pinned to Facade as a direct regression guard.
    let facade = CargoFeatureContext::Facade;
    let generated = generated_cargo_features_for_context(facade)
        .into_iter()
        .map(|feature| {
            (
                feature.name,
                feature.entries.into_iter().collect::<BTreeSet<_>>(),
            )
        })
        .collect::<BTreeMap<_, _>>();

    for spec in catalog() {
        for feature in cargo_features_for_package(facade, spec.id) {
            let entries = generated
                .get(*feature)
                .unwrap_or_else(|| panic!("facade feature {feature} was not generated"));
            for required in spec.requires {
                for required_feature in cargo_features_for_package(facade, required) {
                    assert!(
                        entries.contains(*required_feature),
                        "facade feature {feature} does not enable required package feature {required_feature}"
                    );
                }
            }
        }
    }
}

/// A game reaches Rust scripting only through the facade, so what a package
/// adds to the runtime's script host it also adds to the facade's script crate.
#[test]
fn facade_forwards_every_script_feature_the_runtime_turns_on() {
    let mut compared = 0;
    for spec in catalog() {
        if spec.facade_features.is_empty() {
            continue;
        }
        let facade = generated_cargo_feature_entries_for_package(CargoFeatureContext::Facade, spec.id);
        for entry in generated_cargo_feature_entries_for_package(CargoFeatureContext::Runtime, spec.id) {
            let Some(feature) = entry
                .strip_prefix("acacia-script-host?/")
                .or_else(|| entry.strip_prefix("acacia-script-rs?/"))
            else {
                continue;
            };
            let expected = format!("acacia-script-rs?/{feature}");
            assert!(
                facade.contains(&expected),
                "the facade feature of {} leaves out {expected}, which its runtime feature turns on",
                spec.id
            );
            compared += 1;
        }
    }
    assert!(compared > 0, "no package adds a script feature to the runtime");
}

#[test]
fn facade_feature_entries_reference_real_crates_and_features() {
    let root = workspace_root();
    let mut feature_cache = BTreeMap::<PathBuf, BTreeSet<String>>::new();
    let facade_feature_names = generated_cargo_features_for_context(CargoFeatureContext::Facade)
        .into_iter()
        .map(|feature| feature.name)
        .collect::<BTreeSet<_>>();

    for feature in generated_cargo_features_for_context(CargoFeatureContext::Facade) {
        for entry in &feature.entries {
            if let Some(dependency) = entry.strip_prefix("dep:") {
                let manifest = facade_crate_manifest(&root, dependency);
                assert!(
                    manifest.exists(),
                    "facade feature {} activates dep:{dependency}, but no crate manifest exists at {}",
                    feature.name,
                    manifest.display()
                );
                continue;
            }
            if let Some((crate_token, forwarded)) = entry.split_once('/') {
                let crate_name = crate_token.strip_suffix('?').unwrap_or(crate_token);
                let manifest = facade_crate_manifest(&root, crate_name);
                assert!(
                    manifest.exists(),
                    "facade feature {} forwards {entry}, but no crate manifest exists at {}",
                    feature.name,
                    manifest.display()
                );
                let declared = read_target_feature_names(&manifest, &mut feature_cache).unwrap();
                assert!(
                    declared.contains(forwarded),
                    "facade feature {} forwards {entry}, but {crate_name} declares no feature {forwarded}",
                    feature.name
                );
                continue;
            }
            // A bare token is a local facade feature: one the catalog
            // projects into the facade manifest, or a hand-managed one the
            // manifest declares (`dimension-2d`, `dimension-3d`).
            let facade_manifest = root.join("crates/acacia/Cargo.toml");
            let declared = read_target_feature_names(&facade_manifest, &mut feature_cache).unwrap();
            assert!(
                facade_feature_names.contains(entry) || declared.contains(entry),
                "facade feature {} includes local feature {entry}, but it is not a projected facade feature",
                feature.name
            );
        }
    }
}
