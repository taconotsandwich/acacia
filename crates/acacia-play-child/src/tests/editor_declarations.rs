use crate::emit::editor_declarations::*;
use acacia_script_rs::editor::*;

/// A window declaration under a chosen plugin and id, for the ordering tests.
fn window_entry(plugin: &'static str, id: &'static str) -> EditorDeclaration {
    EditorDeclaration {
        plugin,
        kind: EditorDeclarationKind::Window(EditorWindow {
            id,
            title: "Window",
            category: "Fixture",
            default_dock_area: "Left",
        }),
    }
}

#[test]
fn link_order_cannot_change_the_emitted_document() {
    let forward = [
        window_entry("beta_plugin", "fixture.order.b"),
        window_entry("alpha_plugin", "fixture.order.a"),
    ];
    let mut reversed = forward;
    reversed.reverse();

    assert_eq!(
        declarations_json(&forward).unwrap(),
        declarations_json(&reversed).unwrap()
    );

    let document = declarations_from(&forward);
    let ids: Vec<&str> = document
        .windows
        .iter()
        .map(|window| window.id.as_str())
        .collect();
    assert_eq!(ids, ["fixture.order.a", "fixture.order.b"]);
    assert_eq!(
        document.loaded_plugin_assemblies,
        vec!["alpha_plugin".to_string(), "beta_plugin".to_string()]
    );
}
