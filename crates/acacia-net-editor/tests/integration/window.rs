//! The Network window in an editor that links the crate.

use acacia_editor_rs::{LinkedEditorSession, LinkedEditors};
use acacia_engine_packages::{editor_plugins_for_packages, resolve_engine_packages};
use acacia_net_editor::PACKAGE;

#[test]
fn the_window_is_there_with_networking_and_not_without_it() {
    for (enabled, there) in [(PACKAGE, true), ("acacia-http", false)] {
        let packages = resolve_engine_packages([enabled]).unwrap();
        let plugins = editor_plugins_for_packages(packages.enabled().iter().map(String::as_str));

        let declared = LinkedEditorSession::default().declarations(&plugins).unwrap();

        let window = declared["windows"]
            .as_array()
            .expect("the windows of the declarations")
            .iter()
            .find(|window| window["id"] == "acacia.net.network");
        assert_eq!(window.is_some(), there, "{enabled}: {declared}");
        if let Some(window) = window {
            assert_eq!(window["title"], "Network");
            assert_eq!(window["category"], "Networking");
        }
    }
}
