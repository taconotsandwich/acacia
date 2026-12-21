use super::*;

/// Every field `ManagedEditorDeclarations` serializes, in the order the struct
/// declares them: the declaration kinds the editor's startup surface is
/// made of, then the roster of plugins that contributed at least one of them.
///
/// The snapshots in this module pin exactly that document, so this list is the
/// surface the contract claims to cover. `the_pinned_document_covers_every_field`
/// fails the moment the struct and the list disagree, so a renamed, dropped,
/// added or reordered field cannot slip past the snapshots unnoticed.
const DOCUMENT_FIELDS: [&str; 21] = [
    "agenticTools",
    "windows",
    "commands",
    "menuItems",
    "shortcuts",
    "nodeCreations",
    "tools",
    "assetActions",
    "assetPreviewProviders",
    "overlays",
    "componentEditors",
    "fieldDrawers",
    "buildProcessors",
    "assetPostprocessors",
    "hooks",
    "gizmos",
    "settingsPages",
    "graphSchemas",
    "graphLiveAdapters",
    "graphNodePreviewProviders",
    "loadedPluginAssemblies",
];

/// Pin `document` as a JSON contract snapshot under `name`.
///
/// The module prefix is left off the file name: this module owns its own
/// snapshot directory, so the snapshot's name already identifies it and the
/// checked-in files stay readable.
fn assert_declaration_snapshot(name: &'static str, document: &ManagedEditorDeclarations) {
    let mut settings = insta::Settings::clone_current();
    settings.set_prepend_module_to_snapshot(false);
    settings.bind(|| {
        insta::assert_json_snapshot!(name, document);
    });
}

/// Order every list by the key its entries are identified by.
///
/// The Rust producer already emits a sorted document, but the pinned contract
/// must not lean on that: a producer that stops sorting has to fail its own
/// ordering tests rather than quietly rewrite this snapshot.
fn sorted_document(document: &ManagedEditorDeclarations) -> ManagedEditorDeclarations {
    let mut document = document.clone();
    document.agentic_tools.sort_by(|left, right| left.name.cmp(&right.name));
    document.windows.sort_by(|left, right| left.id.cmp(&right.id));
    document.commands.sort_by(|left, right| left.id.cmp(&right.id));
    document
        .menu_items
        .sort_by(|left, right| (&left.path, &left.command_id).cmp(&(&right.path, &right.command_id)));
    document
        .shortcuts
        .sort_by(|left, right| (&left.command_id, &left.shortcut).cmp(&(&right.command_id, &right.shortcut)));
    document.node_creations.sort_by(|left, right| left.id.cmp(&right.id));
    document.tools.sort_by(|left, right| left.id.cmp(&right.id));
    document.asset_actions.sort_by(|left, right| left.id.cmp(&right.id));
    document
        .asset_preview_providers
        .sort_by(|left, right| left.id.cmp(&right.id));
    document.overlays.sort_by(|left, right| left.id.cmp(&right.id));
    document
        .component_editors
        .sort_by(|left, right| left.component_type.cmp(&right.component_type));
    document
        .field_drawers
        .sort_by(|left, right| left.attribute.cmp(&right.attribute));
    document
        .build_processors
        .sort_by(|left, right| left.type_name.cmp(&right.type_name));
    document
        .asset_postprocessors
        .sort_by(|left, right| left.type_name.cmp(&right.type_name));
    document.hooks.sort_by(|left, right| {
        (&left.kind, &left.type_name, &left.method).cmp(&(&right.kind, &right.type_name, &right.method))
    });
    document.gizmos.sort_by(|left, right| {
        (&left.component, &left.type_name, &left.method).cmp(&(&right.component, &right.type_name, &right.method))
    });
    document
        .settings_pages
        .sort_by(|left, right| left.path.cmp(&right.path));
    document
        .graph_schemas
        .sort_by(|left, right| left.domain.cmp(&right.domain));
    document
        .graph_live_adapters
        .sort_by(|left, right| left.domain.cmp(&right.domain));
    document
        .graph_node_preview_providers
        .sort_by(|left, right| left.domain.cmp(&right.domain));
    document.loaded_plugin_assemblies.sort();
    document
}

/// The whole surface the fixture Rust plugin declares, pinned.
///
/// The fixture declares one of every kind, so the snapshot covers each list
/// with real content: a lane that renames a field, drops a value or changes
/// how a declaration is projected has to re-accept this file to land.
#[test]
fn the_rust_plugin_declaration_surface_is_pinned() {
    let document = sorted_document(&rust_fixture::declarations());

    assert_declaration_snapshot("rust_plugin_declaration_contract", &document);
}

/// The document's own shape, pinned separately from any producer.
///
/// A kind no producer happens to declare is still a field of the document, and
/// the empty document is where a rename or a removal of such a field shows up.
#[test]
fn the_empty_declaration_document_shape_is_pinned() {
    assert_declaration_snapshot(
        "empty_declaration_document_contract",
        &ManagedEditorDeclarations::default(),
    );
}

#[test]
fn the_pinned_document_covers_every_field() {
    let expected = format!(
        "{{{}}}",
        DOCUMENT_FIELDS
            .iter()
            .map(|field| format!("\"{field}\":[]"))
            .collect::<Vec<String>>()
            .join(",")
    );

    assert_eq!(
        serde_json::to_string(&ManagedEditorDeclarations::default()).unwrap(),
        expected,
        "the fields this module pins must match `ManagedEditorDeclarations` one \
         for one and in order; change `DOCUMENT_FIELDS` and re-accept both \
         contract snapshots in the same commit as the struct change"
    );
}
