//! The declaration document: how entries a plugin declares group and sort,
//! whatever order the slice links them in.

use acacia_script_manifest::editor::{DeclarationLevel, ManagedEditorDeclarations};

use super::declarations_json as declarations_json_at;
use crate::editor::*;

/// The document `entries` build at the project level.
fn declarations_from(entries: &[EditorDeclaration]) -> ManagedEditorDeclarations {
    super::declarations_from(entries, DeclarationLevel::Project)
}

/// The encoded document `entries` build at the project level.
fn declarations_json(entries: &[EditorDeclaration]) -> Result<String, serde_json::Error> {
    declarations_json_at(entries, DeclarationLevel::Project)
}

#[test]
fn field_drawer_names_are_qualified_only_for_rust_attributes() {
    let drawer = |attribute| EditorDeclaration {
        plugin: "drawers",
        kind: EditorDeclarationKind::FieldDrawer(EditorFieldDrawer {
            attribute,
            drawer_type: "drawers::Slider",
            supports_multi_edit: false,
        }),
    };
    let declarations = declarations_from(&[
        drawer("ranges::Slider"),
        drawer("script://GameAssembly/Game.SliderAttribute"),
    ]);
    assert_eq!(
        declarations
            .field_drawers
            .iter()
            .map(|drawer| drawer.attribute.as_str())
            .collect::<Vec<_>>(),
        [
            "script://GameAssembly/Game.SliderAttribute",
            "script://Rust/ranges::Slider"
        ]
    );
}

/// A window declaration under a chosen plugin and id, for the ordering tests.
fn window_entry(plugin: &'static str, id: &'static str) -> EditorDeclaration {
    EditorDeclaration {
        plugin,
        kind: EditorDeclarationKind::Window(EditorWindowDescriptor {
            id,
            title: "Window",
            category: "Fixture",
            default_dock_area: "Left",
            instances: Default::default(),
            opens: &[],
        }),
    }
}

#[test]
fn a_windows_instance_policy_reaches_the_shared_declaration_document() {
    let mut entry = window_entry("palette_plugin", "palette");
    let EditorDeclarationKind::Window(ref mut window) = entry.kind else {
        unreachable!();
    };
    window.instances = acacia_script_manifest::editor::EditorWindowInstances::Multiple;
    let document = acacia_script_manifest::editor::parse_declarations(&declarations_json(&[entry]).unwrap()).unwrap();
    assert_eq!(
        document.windows[0].instances,
        acacia_script_manifest::editor::EditorWindowInstances::Multiple
    );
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
    let ids: Vec<&str> = document.windows.iter().map(|window| window.id.as_str()).collect();
    assert_eq!(ids, ["fixture.order.a", "fixture.order.b"]);
    assert_eq!(
        document.loaded_plugin_assemblies,
        vec!["alpha_plugin".to_string(), "beta_plugin".to_string()]
    );
}

#[test]
fn asset_postprocessor_declarations_are_emitted_and_sorted_like_build_processors() {
    let entry = |type_name, order| EditorDeclaration {
        plugin: "asset_rules",
        kind: EditorDeclarationKind::AssetPostprocessor(EditorAssetPostprocessor { type_name, order }),
    };
    let entries = [entry("rules::Z", -5), entry("rules::A", 0), entry("rules::B", 0)];
    let document = declarations_from(&entries);
    let ordered: Vec<_> = document
        .asset_postprocessors
        .iter()
        .map(|entry| (entry.type_name.as_str(), entry.order))
        .collect();
    assert_eq!(ordered, [("rules::Z", -5), ("rules::A", 0), ("rules::B", 0)]);
    let json = declarations_json(&entries).unwrap();
    assert_eq!(
        acacia_script_manifest::editor::parse_declarations(&json).unwrap(),
        document
    );
    let mut reversed = entries;
    reversed.reverse();
    assert_eq!(declarations_json(&reversed).unwrap(), json);
}

fn hook_entry(kind: &'static str, type_name: &'static str, method: &'static str, order: i32) -> EditorDeclaration {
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
        .map(|hook| format!("{} {}::{} {}", hook.kind, hook.type_name, hook.method, hook.order))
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

fn gizmo_entry(type_name: &'static str, method: &'static str) -> EditorDeclaration {
    EditorDeclaration {
        plugin: "gizmos_plugin",
        kind: EditorDeclarationKind::GizmoDrawer(EditorGizmoDrawer {
            component: "gizmos_plugin::Turret",
            type_name,
            method,
            selected: true,
            not_selected: false,
        }),
    }
}

#[test]
fn gizmo_drawers_are_emitted_by_type_then_method() {
    let entries = [
        gizmo_entry("gizmos::z", "range"),
        gizmo_entry("gizmos::a", "range"),
        gizmo_entry("gizmos::a", "aim"),
    ];

    let document = declarations_from(&entries);
    let drawers: Vec<String> = document
        .gizmos
        .iter()
        .map(|drawer| format!("{} {}::{}", drawer.component, drawer.type_name, drawer.method))
        .collect();
    assert_eq!(
        drawers,
        [
            "gizmos_plugin::Turret gizmos::a::aim",
            "gizmos_plugin::Turret gizmos::a::range",
            "gizmos_plugin::Turret gizmos::z::range",
        ]
    );
    assert!(
        document
            .gizmos
            .iter()
            .all(|drawer| drawer.selected && !drawer.not_selected)
    );
}
