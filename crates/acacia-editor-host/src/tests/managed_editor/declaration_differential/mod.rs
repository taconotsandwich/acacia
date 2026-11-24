use std::collections::HashSet;
use std::hash::Hash;

mod declared_menu_items;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod editor_events;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod live_lifecycle;
mod managed_reload;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod menu_state;
mod overlays;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod recovery;
mod snapshot_errors;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod undo_scope;
mod window_initialization;
mod window_restart;
mod window_restart_dock;
mod window_serialization;
mod windows;

use super::*;

pub(crate) use crate::managed_editor::fixture::{
    self, FIXTURE_ASSEMBLY, MANAGED_TEST_LOCK, dotnet_build, fixture_project, managed_editor_dir,
    write,
};

/// The C# fixture plugin, kept beside this module as real C# so it reads and
/// diffs as C#. It declares the same declarations as the Rust fixture in
/// [`super::rust_producer`].
const FIXTURE_PLUGIN_SOURCE: &str = include_str!("fixture_plugin.cs");

/// The fixture's build processor, in its own file because its namespace is what
/// the declaration's `typeName` is made of.
const FIXTURE_BUILD_PROCESSOR_SOURCE: &str = include_str!("fixture_build_processor.cs");
const FIXTURE_ASSET_POSTPROCESSOR_SOURCE: &str = include_str!("fixture_asset_postprocessor.cs");

#[test]
fn declaration_differential_rejects_an_omitted_field_drawer() {
    let mut document = rust_fixture::declarations();
    document.field_drawers.clear();
    assert!(std::panic::catch_unwind(|| assert_one_declaration_of_each_kind(&document)).is_err());
}

/// The same extension declared in C# and in Rust must produce the same document.
///
/// The managed document always carries the editor's own builtin declarations,
/// so the comparison is against the difference between the document loaded with
/// the fixture assembly and the one loaded without any plugin: per kind, the
/// entries whose identity the pluginless document does not already have. That
/// difference is re-encoded through `ManagedEditorDeclarations`, the type both
/// producers decode to, so the two strings under comparison come out of one
/// serializer and any difference is a difference in the declarations.
#[test]
fn declaration_differential_the_two_producers_emit_equivalent_declarations() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet_dir = managed_editor_dir();
    let fixture_dir = tempfile::tempdir().expect("create the C# fixture project directory");
    let assembly = build_fixture_assembly(&dotnet_dir, fixture_dir.path(), FIXTURE_PLUGIN_SOURCE);

    let builtin = load_startup_declarations(None)
        .expect("load the managed editor's declarations without any plugin");
    let with_fixture = load_startup_declarations(Some(&assembly))
        .expect("load the managed editor's declarations with the C# fixture plugin");
    let added = added_declarations(&with_fixture, &builtin);

    assert_one_declaration_of_each_kind(&added);

    let managed_json = serde_json::to_string(&added).expect("encode the managed fixture subset");
    let mut rust: ManagedEditorDeclarations =
        serde_json::from_str(&rust_fixture::document_json()).expect("decode the Rust fixture");
    assert_eq!(
        rust.graph_schemas.len(),
        1,
        "the Rust fixture must declare the graph schema the managed editor cannot"
    );
    rust.graph_schemas.clear();
    let rust_json = serde_json::to_string(&rust).expect("encode the Rust fixture document");

    println!("csharp: {managed_json}");
    println!("rust:   {rust_json}");
    assert!(
        managed_json == rust_json,
        "the C# and Rust producers must emit byte-equal declarations:\n{}",
        line_diff(&managed_json, &rust_json)
    );
}

/// Each kind has exactly one entry, so an empty or partial
/// difference can never pass the byte comparison by being empty on both sides.
fn assert_one_declaration_of_each_kind(added: &ManagedEditorDeclarations) {
    for (kind, count) in [
        ("windows", added.windows.len()),
        ("commands", added.commands.len()),
        ("menuItems", added.menu_items.len()),
        ("shortcuts", added.shortcuts.len()),
        ("nodeCreations", added.node_creations.len()),
        ("tools", added.tools.len()),
        ("assetActions", added.asset_actions.len()),
        ("assetPreviewProviders", added.asset_preview_providers.len()),
        ("overlays", added.overlays.len()),
        ("componentEditors", added.component_editors.len()),
        ("fieldDrawers", added.field_drawers.len()),
        ("buildProcessors", added.build_processors.len()),
        ("assetPostprocessors", added.asset_postprocessors.len()),
        ("hooks", added.hooks.len()),
        ("gizmos", added.gizmos.len()),
        ("settingsPages", added.settings_pages.len()),
    ] {
        assert_eq!(
            count, 1,
            "the C# fixture must add exactly one `{kind}` declaration to the editor's builtins"
        );
    }

    assert_eq!(
        added.loaded_plugin_assemblies,
        vec![FIXTURE_ASSEMBLY.to_string()],
        "the fixture assembly must be the only plugin the managed document gained"
    );
}

/// The declarations `with_fixture` has and `builtin` does not, per kind, by the
/// field that identifies an entry of that kind.
fn added_declarations(
    with_fixture: &ManagedEditorDeclarations,
    builtin: &ManagedEditorDeclarations,
) -> ManagedEditorDeclarations {
    ManagedEditorDeclarations {
        agentic_tools: Vec::new(),
        windows: added(&with_fixture.windows, &builtin.windows, |entry| {
            entry.id.clone()
        }),
        commands: added(&with_fixture.commands, &builtin.commands, |entry| {
            entry.id.clone()
        }),
        menu_items: added(&with_fixture.menu_items, &builtin.menu_items, |entry| {
            (entry.path.clone(), entry.command_id.clone())
        }),
        shortcuts: added(&with_fixture.shortcuts, &builtin.shortcuts, |entry| {
            (entry.command_id.clone(), entry.shortcut.clone())
        }),
        node_creations: added(
            &with_fixture.node_creations,
            &builtin.node_creations,
            |entry| entry.id.clone(),
        ),
        tools: added(&with_fixture.tools, &builtin.tools, |entry| {
            entry.id.clone()
        }),
        asset_actions: added(
            &with_fixture.asset_actions,
            &builtin.asset_actions,
            |entry| entry.id.clone(),
        ),
        asset_preview_providers: added(
            &with_fixture.asset_preview_providers,
            &builtin.asset_preview_providers,
            |entry| entry.id.clone(),
        ),
        overlays: added(&with_fixture.overlays, &builtin.overlays, |entry| {
            entry.id.clone()
        }),
        component_editors: added(
            &with_fixture.component_editors,
            &builtin.component_editors,
            |entry| entry.component_type.clone(),
        ),
        field_drawers: added(
            &with_fixture.field_drawers,
            &builtin.field_drawers,
            |entry| entry.attribute.clone(),
        ),
        build_processors: added(
            &with_fixture.build_processors,
            &builtin.build_processors,
            |entry| entry.type_name.clone(),
        ),
        asset_postprocessors: added(
            &with_fixture.asset_postprocessors,
            &builtin.asset_postprocessors,
            |entry| entry.type_name.clone(),
        ),
        hooks: added(&with_fixture.hooks, &builtin.hooks, |entry| {
            (
                entry.kind.clone(),
                entry.type_name.clone(),
                entry.method.clone(),
            )
        }),
        gizmos: added(&with_fixture.gizmos, &builtin.gizmos, |entry| {
            (
                entry.component.clone(),
                entry.type_name.clone(),
                entry.method.clone(),
            )
        }),
        settings_pages: added(
            &with_fixture.settings_pages,
            &builtin.settings_pages,
            |entry| entry.path.clone(),
        ),
        graph_schemas: added(
            &with_fixture.graph_schemas,
            &builtin.graph_schemas,
            |entry| entry.domain.clone(),
        ),
        loaded_plugin_assemblies: added(
            &with_fixture.loaded_plugin_assemblies,
            &builtin.loaded_plugin_assemblies,
            Clone::clone,
        ),
    }
}

fn added<T: Clone, K: Eq + Hash>(
    with_fixture: &[T],
    builtin: &[T],
    identity: impl Fn(&T) -> K,
) -> Vec<T> {
    let known: HashSet<K> = builtin.iter().map(&identity).collect();
    with_fixture
        .iter()
        .filter(|entry| !known.contains(&identity(entry)))
        .cloned()
        .collect()
}

/// The two documents side by side, one pretty-printed line at a time, so a
/// failure names the field that differs instead of printing two long lines.
fn line_diff(managed: &str, rust: &str) -> String {
    let managed_document = pretty(managed);
    let rust_document = pretty(rust);
    let managed_lines: Vec<&str> = managed_document.lines().collect();
    let rust_lines: Vec<&str> = rust_document.lines().collect();

    let mut report = String::new();
    for index in 0..managed_lines.len().max(rust_lines.len()) {
        let left = managed_lines.get(index).copied().unwrap_or("<missing>");
        let right = rust_lines.get(index).copied().unwrap_or("<missing>");
        if left != right {
            report.push_str(&format!(
                "line {}:\n  csharp: {left}\n  rust:   {right}\n",
                index + 1
            ));
        }
    }
    report
}

fn pretty(json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(json)
        .and_then(|value| serde_json::to_string_pretty(&value))
        .unwrap_or_else(|_| json.to_string())
}

/// Build the C# fixture with `plugin_source` as its plugin and the fixture's
/// build processor beside it, and return its dll.
pub(crate) fn build_fixture_assembly(
    dotnet_dir: &Path,
    directory: &Path,
    plugin_source: &str,
) -> PathBuf {
    fixture::build_fixture_assembly(
        dotnet_dir,
        directory,
        &[
            ("FixturePlugin.cs", plugin_source),
            ("StripDebugSymbols.cs", FIXTURE_BUILD_PROCESSOR_SOURCE),
            ("GenerateThumbnails.cs", FIXTURE_ASSET_POSTPROCESSOR_SOURCE),
        ],
    )
}
