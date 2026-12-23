use super::{cargo_feature_env_var, packages_enabled_by_cargo_features_with};
use crate::{
    CargoFeatureContext, cargo_feature_context_for_crate, cargo_features_for_packages, engine_package_runs_in_role,
    engine_packages_for_role, generated_cargo_features_for_context, generated_default_cargo_features_for_context,
    resolve_engine_packages, scoped_cargo_features,
};

#[test]
fn cargo_feature_env_var_matches_the_name_cargo_exports() {
    assert_eq!(
        cargo_feature_env_var("editor-package-acacia-post"),
        "CARGO_FEATURE_EDITOR_PACKAGE_ACACIA_POST"
    );
}

#[test]
fn package_selection_follows_the_activated_cargo_features() {
    assert_eq!(
        packages_enabled_by_cargo_features_with(CargoFeatureContext::EditorApp, |feature| {
            matches!(
                feature,
                "editor-package-acacia-rendering" | "editor-package-acacia-post"
            )
        }),
        vec!["acacia-rendering", "acacia-post"]
    );
    assert!(packages_enabled_by_cargo_features_with(CargoFeatureContext::EditorApp, |_| false).is_empty());
}

#[test]
fn generated_cli_default_includes_base_and_package_features() {
    let context = CargoFeatureContext::Cli;
    let mut expected = Vec::from(["build", "run", "test", "lighting"].map(str::to_owned));
    expected.extend(
        generated_cargo_features_for_context(context)
            .into_iter()
            .map(|feature| feature.name),
    );

    assert_eq!(generated_default_cargo_features_for_context(context), Some(expected));
}

#[test]
fn generated_editor_app_default_includes_package_features() {
    let context = CargoFeatureContext::EditorApp;
    let expected = generated_cargo_features_for_context(context)
        .into_iter()
        .map(|feature| feature.name)
        .collect::<Vec<_>>();

    assert_eq!(generated_default_cargo_features_for_context(context), Some(expected));
}

#[test]
fn runtime_has_no_generated_default() {
    assert_eq!(
        generated_default_cargo_features_for_context(CargoFeatureContext::Runtime),
        None
    );
}

#[test]
fn scoped_cli_features_include_lighting_for_rendering3d() {
    for (package, base_features) in [
        ("acacia-rendering2d", ["build", "run", "test"].as_slice()),
        ("acacia-rendering3d", ["build", "run", "test", "lighting"].as_slice()),
    ] {
        let packages = resolve_engine_packages([package]).unwrap();
        let mut expected = base_features
            .iter()
            .map(|feature| feature.to_string())
            .collect::<Vec<_>>();
        expected.extend(cargo_features_for_packages(CargoFeatureContext::Cli, &packages));

        assert_eq!(scoped_cargo_features(CargoFeatureContext::Cli, &packages), expected);
    }
}

#[test]
fn scoped_play_child_and_test_runner_features_start_with_their_base_members() {
    let packages = resolve_engine_packages(["acacia-rendering2d"]).unwrap();

    for (context, base_features) in [
        (
            CargoFeatureContext::PlayChild,
            ["play-backend", "gamepad", "input-maps", "node-references"].as_slice(),
        ),
        (CargoFeatureContext::TestRunner, ["build"].as_slice()),
    ] {
        let mut expected = base_features
            .iter()
            .map(|feature| feature.to_string())
            .collect::<Vec<_>>();
        expected.extend(cargo_features_for_packages(context, &packages));

        assert_eq!(scoped_cargo_features(context, &packages), expected);
    }
}

#[test]
fn scoped_import_features_equal_its_package_features() {
    let packages = resolve_engine_packages(["acacia-rendering2d"]).unwrap();

    assert_eq!(
        scoped_cargo_features(CargoFeatureContext::Import, &packages),
        cargo_features_for_packages(CargoFeatureContext::Import, &packages)
    );
}

#[test]
fn crate_names_map_to_their_cargo_feature_context() {
    for (crate_name, expected) in [
        ("acacia-runtime", CargoFeatureContext::Runtime),
        ("acacia-import", CargoFeatureContext::Import),
        ("acacia-editor-manifest", CargoFeatureContext::EditorManifest),
        ("acacia-editor-cli", CargoFeatureContext::EditorCli),
        ("acacia-play-child", CargoFeatureContext::PlayChild),
        ("acacia-import-cli", CargoFeatureContext::ImportCli),
        ("acacia-build", CargoFeatureContext::Build),
        ("acacia-run", CargoFeatureContext::Run),
        ("acacia-test-runner", CargoFeatureContext::TestRunner),
        ("acacia-cli", CargoFeatureContext::Cli),
        ("acacia-editor-shaders", CargoFeatureContext::EditorShaders),
        ("acacia-editor-app", CargoFeatureContext::EditorApp),
        ("acacia", CargoFeatureContext::Facade),
    ] {
        assert_eq!(
            cargo_feature_context_for_crate(crate_name),
            Some(expected),
            "{crate_name}"
        );
    }
    for unknown in ["", "acacia-ecs", "acacia-dev-fixtures"] {
        assert_eq!(cargo_feature_context_for_crate(unknown), None, "{unknown}");
    }
}

#[test]
fn a_package_runs_in_the_roles_the_catalog_gives_it_runtime_features_for() {
    for (package, client, server) in [
        ("acacia-core", true, true),
        ("acacia-networking", true, true),
        ("acacia-tilemap", true, true),
        ("acacia-rendering", true, false),
        ("acacia-ui", true, false),
        ("acacia-http-server", false, true),
        // Runtime features for neither role: its C# surface is all it has.
        ("acacia-http", true, true),
    ] {
        assert_eq!(
            engine_package_runs_in_role(package, false),
            client,
            "{package} in a player"
        );
        assert_eq!(
            engine_package_runs_in_role(package, true),
            server,
            "{package} in a server"
        );
    }
}

#[test]
fn a_role_gets_its_enabled_packages_in_their_order() {
    let packages = resolve_engine_packages(["acacia-ui", "acacia-http-server"]).unwrap();

    assert_eq!(
        packages.enabled(),
        [
            "acacia-core",
            "acacia-http",
            "acacia-http-server",
            "acacia-input",
            "acacia-rendering",
            "acacia-ui",
            "acacia-window",
        ]
    );
    assert_eq!(
        engine_packages_for_role(&packages, false),
        [
            "acacia-core",
            "acacia-http",
            "acacia-input",
            "acacia-rendering",
            "acacia-ui",
            "acacia-window",
        ]
    );
    assert_eq!(
        engine_packages_for_role(&packages, true),
        ["acacia-core", "acacia-http", "acacia-http-server"]
    );
}
