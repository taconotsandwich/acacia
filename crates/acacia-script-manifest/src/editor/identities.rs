use std::{borrow::Cow, collections::BTreeMap};

use super::{
    ComponentEditorDeclaration, DeclarationError, FieldDrawerDeclaration, ManagedEditorDeclarations, ShortcutChord,
    ShortcutDeclaration, levels::LevelledDeclaration,
};

/// Reject a name two documents declare. With `levelled`, component editor and
/// field drawer targets count too, as they do within one producer.
pub(super) fn validate_declaration_identities<'a>(
    documents: impl IntoIterator<Item = (&'a ManagedEditorDeclarations, &'a str)>,
    levelled: bool,
) -> Result<(), DeclarationError> {
    let mut owners = BTreeMap::new();
    for (declarations, producer) in documents {
        let levelled = levelled
            .then(|| levelled_identities(declarations))
            .into_iter()
            .flatten();
        for (kind, id) in declaration_identities(declarations).chain(levelled) {
            if let Some(first_producer) = owners.insert((kind, id.clone()), producer) {
                return Err(DeclarationError::DuplicateIdentity {
                    kind,
                    id: id.to_string(),
                    first_producer: first_producer.to_string(),
                    second_producer: producer.to_string(),
                });
            }
        }
    }
    Ok(())
}

/// The targets a producer may declare one component editor or field drawer
/// for, which composition then chooses between by level.
fn levelled_identities(declarations: &ManagedEditorDeclarations) -> impl Iterator<Item = (&'static str, Cow<'_, str>)> {
    let editors = declarations
        .component_editors
        .iter()
        .map(|entry| (ComponentEditorDeclaration::KIND, Cow::Borrowed(entry.target())));
    let drawers = declarations
        .field_drawers
        .iter()
        .map(|entry| (FieldDrawerDeclaration::KIND, Cow::Borrowed(entry.target())));
    editors.chain(drawers)
}

/// The names every producer must declare uniquely.
fn declaration_identities(
    declarations: &ManagedEditorDeclarations,
) -> impl Iterator<Item = (&'static str, Cow<'_, str>)> {
    declarations
        .windows
        .iter()
        .map(|entry| ("window", entry.id.as_str()))
        .chain(declarations.routes.iter().map(|entry| ("route", entry.name.as_str())))
        .chain(declarations.commands.iter().map(|entry| ("command", entry.id.as_str())))
        .chain(
            declarations
                .menu_items
                .iter()
                .map(|entry| ("menu item", entry.path.as_str())),
        )
        .map(|(kind, id)| (kind, Cow::Borrowed(id)))
        .chain(
            declarations
                .shortcuts
                .iter()
                .map(|entry| ("shortcut command", command_identity(entry))),
        )
        .chain(
            declarations
                .shortcuts
                .iter()
                .map(|entry| ("shortcut chord", chord_identity(entry))),
        )
        .chain(
            declarations
                .node_creations
                .iter()
                .map(|entry| ("node creation", Cow::Borrowed(entry.id.as_str()))),
        )
        .chain(
            declarations
                .tools
                .iter()
                .map(|entry| ("tool", Cow::Borrowed(entry.id.as_str()))),
        )
        .chain(
            declarations
                .asset_actions
                .iter()
                .map(|entry| ("asset action", Cow::Borrowed(entry.id.as_str()))),
        )
        .chain(
            declarations
                .asset_preview_providers
                .iter()
                .map(|entry| ("asset preview provider", Cow::Borrowed(entry.id.as_str()))),
        )
        .chain(
            declarations
                .overlays
                .iter()
                .map(|entry| ("overlay", Cow::Borrowed(entry.id.as_str()))),
        )
        .chain(
            declarations
                .build_processors
                .iter()
                .map(|entry| ("build processor", Cow::Borrowed(entry.type_name.as_str()))),
        )
        .chain(
            declarations
                .asset_postprocessors
                .iter()
                .map(|entry| ("asset postprocessor", Cow::Borrowed(entry.type_name.as_str()))),
        )
        .chain(
            declarations
                .settings_pages
                .iter()
                .map(|entry| ("settings page", Cow::Borrowed(entry.path.as_str()))),
        )
        .chain(
            declarations
                .graph_schemas
                .iter()
                .map(|entry| ("graph schema", Cow::Borrowed(entry.domain.as_str()))),
        )
        .chain(
            declarations
                .graph_live_adapters
                .iter()
                .map(|entry| ("graph live adapter", Cow::Borrowed(entry.domain.as_str()))),
        )
        .chain(
            declarations
                .graph_node_preview_providers
                .iter()
                .map(|entry| ("graph node preview provider", Cow::Borrowed(entry.domain.as_str()))),
        )
}

/// One command may bind a shortcut in each window context, and at most once
/// globally or per window.
fn command_identity(declaration: &ShortcutDeclaration) -> Cow<'_, str> {
    match &declaration.context {
        Some(window) => Cow::Owned(format!("{} in {window}", declaration.command_id)),
        None => Cow::Borrowed(declaration.command_id.as_str()),
    }
}

/// Two spellings of one chord are one chord, and the same chord in two
/// windows is two shortcuts.
fn chord_identity(declaration: &ShortcutDeclaration) -> Cow<'_, str> {
    let chord = ShortcutChord::parse(&declaration.shortcut)
        .map_or_else(|_| declaration.shortcut.clone(), |chord| chord.to_string());
    match &declaration.context {
        Some(window) => Cow::Owned(format!("{chord} in {window}")),
        None => Cow::Owned(chord),
    }
}
