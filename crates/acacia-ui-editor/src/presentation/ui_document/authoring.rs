//! What the selected element's component takes, where it holds content, what
//! it may bind, and which elements this build offers to insert under it.
//!
//! Every row here presents what the compiler said about the document and what
//! the assembled authoring manifest declares. The shell owns the order and the
//! wording and nothing else: it does not decide what a component takes, which
//! slots exist, or which tags a build offers, so a parameter added to a
//! component, a slot renamed, or a package selected into the build reaches the
//! inspector without the shell being told.
//!
//! A parameter or binding row edits the element's own attribute through the
//! same source-splicing path every other element field takes, so applying one
//! is a source edit followed by a reimport and never a change to a mounted
//! document. A binding's value is the name it reads rather than the value that
//! name carries, so every binding edits as that name and the row says which
//! kind of value the engine expects behind it -- a boolean, an asset, one
//! collection key or several. Writing a new element is not offered here:
//! insertion lives on the Asset Structure context menu, and this states what a
//! build declares so an author can see what that menu is choosing among.

use crate::ui_document::{
    UiAuthoringControl, UiControlSubject, UiDocumentOutlineRow, UiElementControl,
    UiElementTemplateRegistry, UiSlotControl,
};
use acacia_editor::state::AssetEntry;

use acacia_editor::presentation::inspector::InspectorRow;
use acacia_editor::presentation::inspector::blank_inspector_row;

/// The component, slot and declaration rows for the selected element.
///
/// Empty when this build selected no UI package: there is then no authoring
/// manifest, so the compiler describes nothing and there is nothing to offer.
pub(super) fn ui_document_authoring_rows(
    asset: &AssetEntry,
    selected: &UiDocumentOutlineRow,
    source_file: &std::path::Path,
    markup: &str,
) -> Vec<InspectorRow> {
    let description = match crate::ui_document::describe(Some(source_file), markup) {
        Ok(description) => description,
        Err(error) => return vec![super::ui_document_error_row(&error.to_string())],
    };
    let described = description.element_by_identity(selected.id.as_str());
    let mut rows = Vec::new();

    if let Some(element) = described.map(|element| element.source) {
        let controls = crate::ui_document::ui_element_controls(&description, element);
        let (parameters, bindings): (Vec<_>, Vec<_>) = controls
            .into_iter()
            .partition(|control| control.subject == UiControlSubject::Parameter);
        let slots = crate::ui_document::ui_element_slots(&description, element);
        if !parameters.is_empty() || !slots.is_empty() {
            rows.push(ui_authoring_section_row(
                "Component",
                &format!("{} parameters, {} slots", parameters.len(), slots.len()),
            ));
            for control in &parameters {
                rows.push(ui_component_parameter_row(asset, selected, control));
            }
            for slot in &slots {
                rows.push(ui_component_slot_row(asset, selected, slot));
            }
        }
        if !bindings.is_empty() {
            rows.push(ui_authoring_section_row(
                "Bindings",
                &format!("{} bindable", bindings.len()),
            ));
            for control in &bindings {
                rows.push(ui_element_binding_row(asset, selected, control));
            }
        }
    }

    let Ok(manifest) = crate::ui_document::authoring_manifest() else {
        return rows;
    };
    let offered = crate::ui_document::ui_package_element_controls(
        manifest,
        // The registry an insertion actually uses, so a tag the inspector says
        // carries chrome is a tag that inserts with it.
        &UiElementTemplateRegistry::with_builtins(),
    );
    if offered.is_empty() {
        return rows;
    }
    rows.push(ui_authoring_section_row(
        "Elements",
        &format!("{} declared", offered.len()),
    ));
    rows.push(ui_authoring_note_row(
        asset,
        selected,
        "Declared by",
        &match described {
            // A tag no selected package declares is not a judgement the shell
            // makes: it says what the manifest says, and the compiler's own
            // diagnostics say what writing it costs.
            None => "not declared".to_owned(),
            Some(element) if !element.is_declared() => "not declared".to_owned(),
            Some(element) => match (element.owner.as_deref(), templated(&offered, &element.tag)) {
                (Some(owner), true) => format!("{owner}, template"),
                (Some(owner), false) => owner.to_owned(),
                (None, true) => "engine, template".to_owned(),
                (None, false) => "engine".to_owned(),
            },
        },
    ));
    rows.push(ui_authoring_note_row(
        asset,
        selected,
        "Templated",
        &format!(
            "{} of {} carry chrome",
            offered.iter().filter(|element| element.templated).count(),
            offered.len()
        ),
    ));

    rows
}

/// Whether the registry carries authoring chrome for `tag`.
fn templated(offered: &[crate::ui_document::UiPackageElementControl], tag: &str) -> bool {
    offered
        .iter()
        .any(|element| element.tag == tag && element.templated)
}

/// One parameter of the component the selected element expands.
///
/// The label carries what the component says about the parameter -- that it is
/// required, or what it falls back to -- so an author reads the declaration
/// without the value field ever showing something the element does not carry.
fn ui_component_parameter_row(
    asset: &AssetEntry,
    selected: &UiDocumentOutlineRow,
    control: &UiElementControl,
) -> InspectorRow {
    let name = match (control.required, control.default.as_deref()) {
        (true, _) => format!("{} (required)", control.label),
        (false, Some(default)) => format!("{} (default {default})", control.label),
        (false, None) => control.label.clone(),
    };
    let mut row = blank_inspector_row("ui-element-field");
    row.group = String::from("UI Authoring");
    row.name = String::from(name.as_str());
    row.value = String::from(control.value.as_str());
    row.editable = true;
    row.field_key = String::from(control.field.as_str());
    row.component = String::from(selected.id.as_str());
    row.raw_value = String::from(asset.id.as_str());
    row
}

/// One facet of the selected element a binding may drive.
///
/// The value is the name the binding reads, so the row edits a name and the
/// label carries the kind the engine expects that name to supply. An element
/// offers exactly the facets the compiler accepts for its tag and selection
/// mode, so a tag that gained a slot offers it here without a list being
/// edited.
fn ui_element_binding_row(
    asset: &AssetEntry,
    selected: &UiDocumentOutlineRow,
    control: &UiElementControl,
) -> InspectorRow {
    let name = format!("{} ({})", control.label, binding_kind(&control.control));
    let mut row = blank_inspector_row("ui-element-field");
    row.group = String::from("UI Authoring");
    row.name = String::from(name.as_str());
    row.value = String::from(control.value.as_str());
    row.editable = true;
    row.field_key = String::from(control.field.as_str());
    row.component = String::from(selected.id.as_str());
    row.raw_value = String::from(asset.id.as_str());
    row
}

/// What a control says the value behind a name has to be.
fn binding_kind(control: &UiAuthoringControl) -> &'static str {
    match control {
        UiAuthoringControl::Text => "text",
        UiAuthoringControl::Keyword(_) => "keyword",
        UiAuthoringControl::Length => "length",
        UiAuthoringControl::Integer => "integer",
        UiAuthoringControl::Number { .. } => "number",
        UiAuthoringControl::Color => "color",
        UiAuthoringControl::Boolean => "boolean",
        UiAuthoringControl::Asset => "asset",
        UiAuthoringControl::CollectionKey => "collection key",
        UiAuthoringControl::CollectionKeys => "collection keys",
    }
}

/// One place the component holds content, and what supplies it here.
///
/// A slot is a place in a definition rather than a value on this element, so
/// it is read here and filled by writing content, not by editing a field.
fn ui_component_slot_row(
    asset: &AssetEntry,
    selected: &UiDocumentOutlineRow,
    slot: &UiSlotControl,
) -> InspectorRow {
    let name = match slot.name.as_deref() {
        Some(name) => format!("Slot {name}"),
        None => "Content".to_owned(),
    };
    ui_authoring_note_row(
        asset,
        selected,
        name.as_str(),
        match slot.fill {
            Some(_) => "filled here",
            None => "component default",
        },
    )
}

fn ui_authoring_section_row(title: &str, summary: &str) -> InspectorRow {
    let mut row = blank_inspector_row("ui-authoring-section");
    row.group = String::from("UI Authoring");
    row.name = String::from(title);
    row.value = String::from(summary);
    row
}

fn ui_authoring_note_row(
    asset: &AssetEntry,
    selected: &UiDocumentOutlineRow,
    name: &str,
    value: &str,
) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = String::from("UI Authoring");
    row.name = String::from(name);
    row.value = String::from(value);
    row.component = String::from(selected.id.as_str());
    row.raw_value = String::from(asset.id.as_str());
    row
}
