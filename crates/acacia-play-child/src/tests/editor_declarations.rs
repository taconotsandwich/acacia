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

fn hook_entry(
    kind: &'static str,
    type_name: &'static str,
    method: &'static str,
    order: i32,
) -> EditorDeclaration {
    EditorDeclaration {
        plugin: "hooks_plugin",
        kind: EditorDeclarationKind::Hook(EditorHook {
            kind,
            type_name,
            method,
            order,
        }),
    }
}

#[test]
fn hooks_are_emitted_in_run_order() {
    let entries = [
        hook_entry("enteringEditMode", "hooks::a", "back", 0),
        hook_entry("codeInitializing", "hooks::z", "late", 5),
        hook_entry("codeInitializing", "hooks::z", "first", 0),
        hook_entry("codeInitializing", "hooks::a", "first", 0),
        hook_entry("codeLoaded", "hooks::z", "loaded", 0),
    ];

    let document = declarations_from(&entries);
    let hooks: Vec<String> = document
        .hooks
        .iter()
        .map(|hook| {
            format!(
                "{} {}::{} {}",
                hook.kind, hook.type_name, hook.method, hook.order
            )
        })
        .collect();
    assert_eq!(
        hooks,
        [
            "codeLoaded hooks::z::loaded 0",
            "codeInitializing hooks::a::first 0",
            "codeInitializing hooks::z::first 0",
            "codeInitializing hooks::z::late 5",
            "enteringEditMode hooks::a::back 0",
        ]
    );

    let mut reversed = entries;
    reversed.reverse();
    assert_eq!(
        declarations_json(&entries).unwrap(),
        declarations_json(&reversed).unwrap()
    );
}
