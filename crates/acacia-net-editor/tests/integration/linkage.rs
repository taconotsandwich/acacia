//! Catalog ownership and the hosts the crate is linked into.

use acacia_engine_packages::editor_crate_links::editor_crate_links_source;
use acacia_engine_packages::{CargoFeatureContext, editor_plugins_for_packages, package_spec, resolve_engine_packages};
use acacia_net_editor::{PACKAGE, PLUGIN_NAME};

#[test]
fn networking_owns_the_crate_and_brings_its_plugin() {
    let networking = package_spec(PACKAGE).unwrap();
    assert!(networking.crates.contains(&"acacia-net-editor"));
    assert_eq!(networking.editor_crates, ["acacia-net-editor"]);
    assert!(networking.editor_runtime_crates.is_empty());

    for (enabled, brought) in [(PACKAGE, true), ("acacia-http", false)] {
        let packages = resolve_engine_packages([enabled]).unwrap();
        let plugins = editor_plugins_for_packages(packages.enabled().iter().map(String::as_str));
        assert_eq!(
            plugins.iter().any(|plugin| plugin == PLUGIN_NAME),
            brought,
            "{enabled}: {plugins:?}"
        );
    }
}

#[test]
fn both_editors_register_the_crate_and_the_game_does_not() {
    let call = "acacia_net_editor::register(_registry);";
    for (context, linked) in [
        (CargoFeatureContext::EditorApp, true),
        (CargoFeatureContext::EditorCli, true),
        (CargoFeatureContext::PlayChild, false),
    ] {
        assert_eq!(editor_crate_links_source(context).contains(call), linked, "{context:?}");
    }
}

#[test]
fn only_the_editor_with_windows_turns_the_window_on() {
    let networking = package_spec(PACKAGE).unwrap();
    for (entries, with_window) in [
        (networking.editor_app_feature_entries, true),
        (networking.editor_cli_feature_entries, false),
    ] {
        assert!(entries.contains(&"acacia-net-editor/host"), "{entries:?}");
        assert_eq!(entries.contains(&"acacia-net-editor/shell"), with_window, "{entries:?}");
    }
}
