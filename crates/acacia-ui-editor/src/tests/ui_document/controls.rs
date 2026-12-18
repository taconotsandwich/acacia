//! The controls an inspector offers, and the edits they apply.

use acacia_ui_api::{UIAuthoringEntryKind, UIPropertyId};
use acacia_ui_compiler::{UIAuthoredElementRole, UIDocumentDescription, authored_element_role};

use super::{
    UIAuthoringControl, UIControlSubject, ui_element_controls, ui_element_slots, ui_package_element_controls,
    ui_style_property_control,
};
use crate::ui_document::{UIElementTemplateRegistry, authoring_manifest, describe, edit_ui_element_field};

/// A component taking one optional and one required parameter, holding content
/// in a default slot and a named one, used twice: once filling both places and
/// once filling neither.
const COMPONENTS: &str = r#"<!DOCTYPE html><html>
  <body>
    <acacia-component name="x-row">
      <acacia-param name="caption" default="none"></acacia-param>
      <acacia-param name="count" type="number"></acacia-param>
      <div>
        <label>$caption</label>
        <slot></slot>
        <slot name="footer"></slot>
      </div>
    </acacia-component>
    <x-row count="3">
      <label acacia-id="body">body</label>
      <label slot="footer" acacia-id="foot">foot</label>
    </x-row>
    <x-row count="1"></x-row>
  </body>
</html>
"#;

/// One element of each surface a binding can drive.
const SURFACES: &str = r#"<!DOCTYPE html><html>
  <body>
    <input type="range" acacia-id="volume">
    <input type="checkbox" acacia-id="mute">
    <img acacia-id="avatar" src="project://assets/ui/avatar.png" />
    <label acacia-id="title" acacia-bind-text="score">Title</label>
  </body>
</html>
"#;

/// The description of `markup`, which the editor build always has a manifest
/// to produce.
fn described(markup: &str) -> UIDocumentDescription {
    describe(None, markup).expect("this editor build authors UI documents")
}

/// The source node of the element `identity` names.
fn element(description: &UIDocumentDescription, identity: &str) -> u32 {
    description
        .element_by_identity(identity)
        .unwrap_or_else(|| panic!("the document names {identity}"))
        .source
}

/// The source nodes of every component instance, in document order.
fn use_sites(description: &UIDocumentDescription) -> Vec<u32> {
    description.source().elements_by_tag("x-row").collect()
}

/// The control driving `target` on `element`.
fn binding(description: &UIDocumentDescription, element: u32, target: UIPropertyId) -> Option<UIAuthoringControl> {
    ui_element_controls(description, element)
        .into_iter()
        .find(|control| control.subject == UIControlSubject::Binding(target))
        .map(|control| control.control)
}

#[test]
fn a_use_site_offers_one_control_for_every_parameter_the_component_declares() {
    let description = described(COMPONENTS);
    let [filled, _] = use_sites(&description)[..] else {
        panic!("the document uses the component twice");
    };

    let controls = ui_element_controls(&description, filled);
    let params = controls
        .iter()
        .filter(|control| control.subject == UIControlSubject::Parameter)
        .collect::<Vec<_>>();

    assert_eq!(params.len(), 2, "the component declares two parameters");
    assert_eq!(params[0].label, "Caption");
    assert_eq!(params[0].field, "attr:caption");
    assert_eq!(params[0].control, UIAuthoringControl::Text);
    assert_eq!(
        params[0].value, "",
        "the use site passes no caption, so the control shows nothing"
    );
    assert_eq!(params[0].default.as_deref(), Some("none"));
    assert!(!params[0].required, "a parameter with a default is optional");
    assert_eq!(params[1].field, "attr:count");
    assert!(matches!(params[1].control, UIAuthoringControl::Number { .. }));
    assert_eq!(params[1].value, "3");
    assert!(params[1].required, "a parameter with no default is required");
}

#[test]
fn an_element_offers_exactly_the_bindings_the_engine_lets_it_carry() {
    let description = described(SURFACES);
    let volume = element(&description, "volume");
    let mute = element(&description, "mute");
    let avatar = element(&description, "avatar");
    let title = element(&description, "title");

    assert!(matches!(
        binding(&description, volume, UIPropertyId::VALUE),
        Some(UIAuthoringControl::Number { .. })
    ));
    assert_eq!(
        binding(&description, mute, UIPropertyId::CHECKED),
        Some(UIAuthoringControl::Boolean)
    );
    assert_eq!(
        binding(&description, avatar, UIPropertyId::IMAGE),
        Some(UIAuthoringControl::Asset)
    );
    assert_eq!(
        binding(&description, title, UIPropertyId::VALUE),
        None,
        "a label has no value to drive, so no control offers one"
    );
    assert_eq!(
        binding(&description, title, UIPropertyId::TEXT),
        Some(UIAuthoringControl::Text)
    );
}

#[test]
fn a_selection_offers_the_keyed_bindings_the_authored_mode_declares() {
    let description = described(
        r#"<!DOCTYPE html><html><body>
        <acacia-list-view acacia-id="one" aria-multiselectable="false"></acacia-list-view>
        <acacia-list-view acacia-id="many" aria-multiselectable="true"></acacia-list-view>
        <div acacia-id="plain"></div>
        </body></html>"#,
    );
    let one = element(&description, "one");
    let many = element(&description, "many");
    let plain = element(&description, "plain");

    assert_eq!(
        binding(&description, one, UIPropertyId::SELECTED_INDEX),
        Some(UIAuthoringControl::Integer)
    );
    assert_eq!(
        binding(&description, one, UIPropertyId::SELECTED_KEY),
        Some(UIAuthoringControl::CollectionKey)
    );
    assert_eq!(
        binding(&description, one, UIPropertyId::SELECTED_KEYS),
        None,
        "one selection is not several"
    );
    assert_eq!(
        binding(&description, many, UIPropertyId::SELECTED_KEYS),
        Some(UIAuthoringControl::CollectionKeys)
    );
    assert_eq!(binding(&description, many, UIPropertyId::SELECTED_INDEX), None);
    assert_eq!(
        binding(&description, plain, UIPropertyId::SELECTED_KEY),
        None,
        "an element declaring no selection holds none"
    );
}

#[test]
fn a_binding_control_carries_the_name_the_author_wrote() {
    let description = described(SURFACES);
    let title = element(&description, "title");

    let control = ui_element_controls(&description, title)
        .into_iter()
        .find(|control| control.subject == UIControlSubject::Binding(UIPropertyId::TEXT))
        .expect("a label offers a text binding");

    assert_eq!(control.field, "attr:acacia-bind-text");
    assert_eq!(control.label, "Text");
    assert_eq!(control.value, "score", "the control shows the bound name");
    assert!(!control.required, "an element need not bind anything");
}

#[test]
fn a_use_site_describes_the_places_the_component_holds_content() {
    let description = described(COMPONENTS);
    let [filled, empty] = use_sites(&description)[..] else {
        panic!("the document uses the component twice");
    };
    let fill = element(&description, "foot");

    let slots = ui_element_slots(&description, filled);
    assert_eq!(slots.len(), 2, "the component holds two places");
    assert_eq!(slots[0].name, None, "the default slot is declared first");
    assert_eq!(
        slots[0].fill,
        Some(filled),
        "content written straight into the use site fills the default slot"
    );
    assert_eq!(slots[1].name.as_deref(), Some("footer"));
    assert_eq!(slots[1].fill, Some(fill));

    let unfilled = ui_element_slots(&description, empty);
    assert_eq!(
        unfilled.iter().map(|slot| slot.fill).collect::<Vec<_>>(),
        [None, None],
        "a use site writing nothing leaves the component's own content standing"
    );
}

#[test]
fn an_element_that_uses_no_component_offers_no_parameters_and_no_slots() {
    let description = described(SURFACES);
    let title = element(&description, "title");

    assert!(ui_element_slots(&description, title).is_empty());
    assert!(
        !ui_element_controls(&description, title)
            .iter()
            .any(|control| control.subject == UIControlSubject::Parameter)
    );
}

#[test]
fn only_the_elements_the_manifest_declares_and_a_body_holds_are_offered() {
    let manifest = authoring_manifest().expect("this editor build authors UI documents");
    let controls = ui_package_element_controls(&manifest, &UIElementTemplateRegistry::with_builtins());

    let offered = controls.iter().map(|control| control.tag.as_str()).collect::<Vec<_>>();
    let mountable = manifest
        .entries()
        .iter()
        .filter(|entry| entry.kind() == UIAuthoringEntryKind::Element)
        .map(|entry| entry.name())
        .filter(|name| authored_element_role(name) == UIAuthoredElementRole::Mounted)
        .collect::<Vec<_>>();

    assert_eq!(
        offered, mountable,
        "the manifest decides what is offered, and the engine decides what mounts"
    );
    assert!(offered.contains(&"div"));
    assert!(offered.contains(&"img"));
    assert!(
        !offered.contains(&"head"),
        "the document's own frame is declared, but an author never inserts one"
    );
    assert!(
        !offered.contains(&"acacia-component"),
        "a component definition is declared, but it is not an element a body holds"
    );

    let templated = |tag: &str| {
        controls
            .iter()
            .find(|control| control.tag == tag)
            .map(|control| control.templated)
    };
    assert_eq!(templated("button"), Some(true), "the registry dresses a button");
    assert_eq!(
        templated("section"),
        Some(false),
        "a declared tag with no chrome is still offered, and inserted bare"
    );
}

#[test]
fn a_style_property_is_edited_with_the_control_its_registry_row_names() {
    assert_eq!(ui_style_property_control("width"), Some(UIAuthoringControl::Length));
    assert_eq!(ui_style_property_control("color"), Some(UIAuthoringControl::Color));
    assert_eq!(ui_style_property_control("font-family"), Some(UIAuthoringControl::Text));
    assert_eq!(
        ui_style_property_control("opacity"),
        Some(UIAuthoringControl::Number { min: 0.0, max: 1.0 })
    );
    assert_eq!(
        ui_style_property_control("display"),
        Some(UIAuthoringControl::Keyword(vec![
            "block".to_owned(),
            "flex".to_owned(),
            "grid".to_owned(),
            "inline".to_owned(),
            "inline-block".to_owned(),
            "inline-flex".to_owned(),
            "inline-grid".to_owned(),
            "flow-root".to_owned(),
            "contents".to_owned(),
            "list-item".to_owned(),
            "table".to_owned(),
            "inline-table".to_owned(),
            "table-header-group".to_owned(),
            "table-row-group".to_owned(),
            "table-footer-group".to_owned(),
            "table-row".to_owned(),
            "table-cell".to_owned(),
            "table-caption".to_owned(),
            "table-column".to_owned(),
            "table-column-group".to_owned(),
            "none".to_owned(),
        ]))
    );
    assert_eq!(
        ui_style_property_control("not-a-property"),
        None,
        "the editor offers no control for a property the engine does not implement"
    );
}

#[test]
fn applying_a_control_edits_the_source_and_the_document_recompiles() {
    let description = described(SURFACES);
    let volume = element(&description, "volume");
    let control = ui_element_controls(&description, volume)
        .into_iter()
        .find(|control| control.subject == UIControlSubject::Binding(UIPropertyId::VALUE))
        .expect("a slider offers a value binding");

    let edited = edit_ui_element_field(None, SURFACES, "volume", &control.field, "level")
        .expect("the control names a field the element accepts");
    let after = described(&edited);

    assert!(after.compiles(), "the edit leaves an importable document");
    assert_eq!(
        binding(&after, element(&after, "volume"), UIPropertyId::VALUE),
        Some(control.control),
        "the control the element offers does not change with its value"
    );
    assert_eq!(
        after
            .bindings()
            .iter()
            .filter(|binding| {
                binding.target == acacia_ui_compiler::UIBindingTargetDescription::Property(UIPropertyId::VALUE)
            })
            .map(|binding| binding.name.as_str())
            .collect::<Vec<_>>(),
        ["level"],
        "the compiler now reads the binding the control wrote"
    );
}

#[test]
fn an_edit_no_control_offers_is_refused_before_it_reaches_the_file() {
    let refused = edit_ui_element_field(None, SURFACES, "title", "attr:acacia-bind-value", "level")
        .expect_err("a label offers no value binding, and no control names one");

    let message = refused.to_string();
    assert!(
        message.contains("acacia-bind-value") && message.contains("label"),
        "the refusal says which binding the element cannot carry: {message}"
    );
}
