//! The inspector's authoring rows are the compiler's own description of the
//! document and the manifest's own vocabulary, presented.

use super::super::ui_document_inspector_rows;
use acacia_editor::state::AssetEntry;

/// A component taking one defaulted and one required parameter, holding
/// content in a default slot and a named one, used once with only the named
/// slot filled.
const COMPONENT_DOCUMENT: &str = concat!(
    "<html><body>",
    "<ui-component name=\"row\">",
    "<ui-param name=\"caption\" default=\"none\"></ui-param>",
    "<ui-param name=\"count\" type=\"number\"></ui-param>",
    "<panel><label>$caption</label><ui-slot></ui-slot>",
    "<ui-slot name=\"footer\"></ui-slot></panel>",
    "</ui-component>",
    "<ui-use data-acacia-id=\"row-use\" component=\"row\" count=\"3\">",
    "<ui-fill slot=\"footer\"><label data-acacia-id=\"foot\">foot</label></ui-fill>",
    "</ui-use>",
    "</body></html>"
);

/// The inspector rows for `markup` with `element_id` selected.
fn authoring_rows(
    markup: &str,
    element_id: &str,
) -> Vec<acacia_editor::presentation::inspector::InspectorRow> {
    let temp = tempfile::tempdir().unwrap();
    let document_path = temp.path().join("assets/ui/hud.html");
    std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
    std::fs::write(&document_path, markup).unwrap();

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_assets(vec![AssetEntry::new(
        "ui-asset",
        "hud.html",
        "acacia.uicore.compileduidocument",
        "assets/ui/hud.html",
    )]);
    state.select_asset("ui-asset");

    let snapshot = state.snapshot();
    ui_document_inspector_rows(&snapshot, "ui-asset", element_id, false)
        .expect("a selected UI document asset has inspector rows")
        .rows
}

/// The name and value of every row the authoring group owns.
fn authoring_pairs(
    rows: &[acacia_editor::presentation::inspector::InspectorRow],
) -> Vec<(String, String)> {
    rows.iter()
        .filter(|row| row.group.as_str() == "UI Authoring")
        .map(|row| (row.name.to_string(), row.value.to_string()))
        .collect()
}

/// A use site offers one row per parameter the component declares -- not per
/// argument this site happens to pass -- and each row states what the
/// component says about it, so an author reads the declaration rather than
/// inferring it from the markup.
#[test]
fn a_use_site_offers_every_parameter_its_component_declares() {
    let pairs = authoring_pairs(&authoring_rows(COMPONENT_DOCUMENT, "row-use"));

    assert!(
        pairs.contains(&("Caption (default none)".to_string(), String::new())),
        "a defaulted parameter this site does not pass reads empty: {pairs:?}"
    );
    assert!(
        pairs.contains(&("Count (required)".to_string(), "3".to_string())),
        "a required parameter reads the argument this site passes: {pairs:?}"
    );
}

/// A parameter row applies through the same field the editor generated for it,
/// which is the source-splicing route every other element field takes -- so
/// the inspector needs no apply path of its own and can never reach a mounted
/// document.
#[test]
fn a_parameter_row_edits_the_use_sites_own_attribute() {
    let rows = authoring_rows(COMPONENT_DOCUMENT, "row-use");
    let count = rows
        .iter()
        .find(|row| row.name.as_str() == "Count (required)")
        .expect("the required parameter has a row");

    assert_eq!(count.editor_kind.as_str(), "ui-element-field");
    assert_eq!(count.field_key.as_str(), "attr:count");
    assert_eq!(count.component.as_str(), "row-use");
    assert_eq!(count.raw_value.as_str(), "ui-asset");
    assert!(count.editable);

    let edited = crate::ui_document::edit_ui_element_field(
        None,
        COMPONENT_DOCUMENT,
        count.component.as_str(),
        count.field_key.as_str(),
        "7",
    )
    .expect("the generated field is one the editor applies");
    assert!(
        edited.contains("count=\"7\""),
        "the edit reaches the use site's own attribute: {edited}"
    );
}

/// Slots are places in a definition rather than values on the use site, so
/// they are read here: every slot the component declares, and whether this
/// site supplies it or leaves the component's own content standing.
#[test]
fn a_use_site_reads_every_slot_and_what_supplies_it() {
    let rows = authoring_rows(COMPONENT_DOCUMENT, "row-use");
    let pairs = authoring_pairs(&rows);

    assert!(
        pairs.contains(&("Content".to_string(), "component default".to_string())),
        "the default slot holds nothing at this site: {pairs:?}"
    );
    assert!(
        pairs.contains(&("Slot footer".to_string(), "filled here".to_string())),
        "the named slot is filled by this site's own fill: {pairs:?}"
    );
    for row in rows.iter().filter(|row| {
        row.group.as_str() == "UI Authoring" && row.name.as_str().starts_with("Slot ")
    }) {
        assert!(
            !row.editable,
            "a slot is filled by writing content, not by editing a field"
        );
    }
}

/// The vocabulary an author may write is the manifest's, counted here rather
/// than restated: a package selected into the build changes what the inspector
/// reports without the shell keeping an element list of its own. Writing one
/// is the Asset Structure context menu's job; this says what it chooses among.
#[test]
fn the_elements_this_build_declares_are_reported_from_the_manifest() {
    let pairs = authoring_pairs(&authoring_rows(COMPONENT_DOCUMENT, "row-use"));
    let manifest = crate::ui_document::authoring_manifest().expect("this build imports UI");
    let declared = crate::ui_document::ui_package_element_controls(
        manifest,
        &crate::ui_document::UiElementTemplateRegistry::with_builtins(),
    );
    let templated = declared.iter().filter(|element| element.templated).count();

    assert!(
        pairs.contains(&(
            "Elements".to_string(),
            format!("{} declared", declared.len())
        )),
        "the manifest decides how many elements are offered: {pairs:?}"
    );
    assert!(
        pairs.contains(&(
            "Templated".to_string(),
            format!("{templated} of {} carry chrome", declared.len())
        )),
        "the registry decides how many of them insert dressed: {pairs:?}"
    );
}

/// The tag's own declaration is read from the manifest too, so an author sees
/// which package owns the element they selected and whether inserting one
/// brings the editor's authoring chrome with it.
#[test]
fn the_selected_elements_tag_reads_the_package_that_declares_it() {
    let pairs = authoring_pairs(&authoring_rows(COMPONENT_DOCUMENT, "foot"));
    assert!(
        pairs.contains(&("Declared by".to_string(), "engine, template".to_string())),
        "a core tag the registry dresses says both: {pairs:?}"
    );
}

/// An element that is not a use site has no component to read, so the
/// inspector offers what the build declares and nothing about parameters.
#[test]
fn an_element_that_uses_no_component_offers_no_parameters() {
    let pairs = authoring_pairs(&authoring_rows(COMPONENT_DOCUMENT, "foot"));

    assert!(
        !pairs.iter().any(|(name, _)| name == "Component"),
        "there is no component section without a component: {pairs:?}"
    );
    assert!(
        pairs.iter().any(|(name, _)| name == "Elements"),
        "the elements a build declares do not depend on the selection: {pairs:?}"
    );
}

/// A document whose panel declares it holds several selected records, which is
/// what makes the multiple-keyed selection binding available on it.
const SELECTION_DOCUMENT: &str = concat!(
    "<html><body>",
    "<panel data-acacia-id=\"records\" selection-mode=\"multiple\">",
    "<label data-acacia-id=\"row\">row</label>",
    "</panel>",
    "</body></html>"
);

/// The bindings offered are the ones the compiler says the element can carry,
/// each labelled with the kind of value the engine expects behind the name --
/// so an author is offered nothing the compiler would reject and is shown
/// nothing it would accept.
#[test]
fn an_element_offers_every_binding_the_compiler_says_it_can_carry() {
    let names = authoring_pairs(&authoring_rows(COMPONENT_DOCUMENT, "foot"))
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>();

    let description = crate::ui_document::describe(None, COMPONENT_DOCUMENT)
        .expect("the document compiles against this build");
    let element = description
        .element_by_identity("foot")
        .expect("the label is described");
    assert!(
        !element.bindable().is_empty(),
        "a label carries bindings for this test to be about anything"
    );

    assert!(
        names.iter().any(|i: &String| i == "Bindings"),
        "an element that can carry a binding has a binding section: {names:?}"
    );
    for expected in ["Text (text)", "Visible (boolean)", "Enabled (boolean)"] {
        assert!(
            names.iter().any(|i: &String| i == expected),
            "`{expected}` is one of the bindings a label carries: {names:?}"
        );
    }
    let offered = names
        .iter()
        .filter(|name| name.ends_with(')') && name.contains(" ("))
        .count();
    assert!(
        offered >= element.bindable().len(),
        "every bindable facet has a row: {names:?}"
    );
}

/// A selection binding carries collection keys, and the row says so, so an
/// author writing the name behind it knows what the name has to supply.
#[test]
fn a_selection_binding_reads_as_the_collection_keys_it_drives() {
    let names = authoring_pairs(&authoring_rows(SELECTION_DOCUMENT, "records"))
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>();

    assert!(
        names
            .iter()
            .any(|i: &String| i == "Selected Keys (collection keys)"),
        "declaring a multiple selection is what offers the keyed binding: {names:?}"
    );
    assert!(
        !names
            .iter()
            .any(|i: &String| i == "Selected Key (collection key)"),
        "the single-keyed binding belongs to a single selection: {names:?}"
    );
}

/// A binding row applies through the same source-splicing field every other
/// element field takes, and what it writes is the name the binding reads.
#[test]
fn a_binding_row_edits_the_elements_own_binding_attribute() {
    let rows = authoring_rows(COMPONENT_DOCUMENT, "foot");
    let visible = rows
        .iter()
        .find(|row| row.name.as_str() == "Visible (boolean)")
        .expect("a label may bind its visibility");

    assert_eq!(visible.editor_kind.as_str(), "ui-element-field");
    assert_eq!(visible.field_key.as_str(), "attr:data-bind-visible");
    assert_eq!(visible.component.as_str(), "foot");
    assert_eq!(visible.raw_value.as_str(), "ui-asset");
    assert!(visible.editable);

    let edited = crate::ui_document::edit_ui_element_field(
        None,
        COMPONENT_DOCUMENT,
        visible.component.as_str(),
        visible.field_key.as_str(),
        "hud.ready",
    )
    .expect("the generated field is one the editor applies");
    assert!(
        edited.contains("data-bind-visible=\"hud.ready\""),
        "the edit writes the name the binding reads: {edited}"
    );
}
