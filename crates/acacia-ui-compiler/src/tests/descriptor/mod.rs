//! Describing a document: what an author wrote, and what the engine reads it
//! as.

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UIAuthoringEntryKind, UIAuthoringFragment, UIAuthoringManifest, UIBindingId, UIPropertyId};
use acacia_ui_core::UIAuthoredElementRole;
use acacia_ui_core::compiled::CompiledBindingKind;

use super::{
    UIAttributeRole, UIBindingTargetDescription, UIDocumentDescription, UIElementDescription, describe_ui_document,
};
use crate::diagnostic::UICompileErrorKind;
use crate::manifest::assemble_authoring_manifest;
use crate::source::UISourceRange;

/// A package that owns one element, standing in for any engine package a
/// project selects.
const PACKAGE_OWNER: &str = "acacia-test-package";

fn manifest() -> UIAuthoringManifest {
    assemble_authoring_manifest(&[]).expect("the engine's own fragments merge")
}

fn manifest_with_package() -> UIAuthoringManifest {
    let owner = DescriptorKey::new(PACKAGE_OWNER).expect("the package key is valid");
    let extension = DescriptorKey::new("acacia-test-package.ui").expect("the extension key is valid");
    let fragment = UIAuthoringFragment::new(owner, u32::MAX)
        .with_runtime_extension(extension)
        .package_entry(UIAuthoringEntryKind::Element, "gizmo", "test_package_ui")
        .expect("gizmo is a descriptor name");
    assemble_authoring_manifest(&[fragment]).expect("one package merges with the engine")
}

fn describe(markup: &str) -> UIDocumentDescription {
    describe_ui_document("ui/test.html", &format!("<!DOCTYPE html>{markup}"), &manifest())
}

/// The described element with tag `tag`, which the caller expects to be the
/// only one.
fn element<'a>(description: &'a UIDocumentDescription, tag: &str) -> &'a UIElementDescription {
    description
        .elements()
        .iter()
        .find(|element| element.tag == tag)
        .unwrap_or_else(|| panic!("<{tag}> is described"))
}

/// The role of every described element, by tag.
fn roles(description: &UIDocumentDescription) -> Vec<(&str, UIAuthoredElementRole)> {
    description
        .elements()
        .iter()
        .map(|element| (element.tag.as_str(), element.role))
        .collect()
}

#[test]
fn an_element_is_described_as_the_manifest_declares_it() {
    let manifest = manifest_with_package();
    let description = describe_ui_document(
        "ui/test.html",
        "<!DOCTYPE html><html><body><div></div><gizmo></gizmo></body></html>",
        &manifest,
    );

    let div = element(&description, "div");
    let gizmo = element(&description, "gizmo");
    assert_eq!(
        div.declared,
        manifest
            .entry(UIAuthoringEntryKind::Element, "div")
            .map(|entry| entry.id()),
        "an element is named by the identity the manifest filed it under"
    );
    assert_eq!(div.owner, None, "the engine owns its own elements");
    assert_eq!(gizmo.owner.as_deref(), Some(PACKAGE_OWNER));
    let [package] = description.packages() else {
        panic!("the document needs one package");
    };
    assert_eq!(package.owner, PACKAGE_OWNER);
    assert_eq!(package.schema_version, u32::MAX);
    assert_eq!(
        package.runtime_extension.as_deref(),
        Some("acacia-test-package.ui"),
        "a mount has to have loaded what the package declares"
    );
    assert_eq!(
        package.elements,
        [gizmo.source],
        "the package descriptor names the elements that need it"
    );
}

#[test]
fn a_tag_no_package_declares_is_described_and_rejected() {
    let description = describe("<html><body><gizmo></gizmo></body></html>");

    let gizmo = element(&description, "gizmo");
    assert!(
        !gizmo.is_declared(),
        "an element is described whether or not it is declared"
    );
    assert!(gizmo.owner.is_none());
    assert!(description.packages().is_empty());
    let [error] = description.diagnostics() else {
        panic!("one element is undeclared");
    };
    assert_eq!(
        error.kind,
        UICompileErrorKind::UnknownElement {
            tag: "gizmo".to_owned()
        }
    );
    assert_eq!(
        error.kind.rejected_value(),
        Some("gizmo"),
        "the value is answered rather than read back out of the message"
    );
    assert!(!description.compiles());
}

#[test]
fn the_document_frame_and_the_definitions_are_told_from_what_mounts() {
    let description = describe(
        "<html><head><style></style></head><body>\
         <acacia-component name=\"x-card\">\
         <acacia-param name=\"tone\" default=\"calm\"></acacia-param>\
         <div><slot></slot></div>\
         </acacia-component>\
         <x-card><span>hi</span></x-card>\
         </body></html>",
    );

    assert!(description.compiles());
    assert_eq!(
        roles(&description),
        [
            ("html", UIAuthoredElementRole::Document),
            ("head", UIAuthoredElementRole::Document),
            ("style", UIAuthoredElementRole::Document),
            ("body", UIAuthoredElementRole::Document),
            ("acacia-component", UIAuthoredElementRole::Definition),
            ("acacia-param", UIAuthoredElementRole::Definition),
            ("div", UIAuthoredElementRole::Mounted),
            ("slot", UIAuthoredElementRole::Definition),
            ("x-card", UIAuthoredElementRole::Definition),
            ("span", UIAuthoredElementRole::Mounted),
        ],
        "the frame carries the file, a definition is expanded away, the rest mounts"
    );
    let named: Vec<&str> = description
        .elements()
        .iter()
        .filter(|element| element.takes_identity())
        .map(|element| element.tag.as_str())
        .collect();
    assert_eq!(
        named,
        ["acacia-component", "acacia-param", "div", "slot", "x-card", "span"],
        "the document's own frame is the only thing an author never names"
    );
}

#[test]
fn an_attribute_is_described_as_identity_binding_or_authored() {
    let description = describe(
        "<html><body>\
         <label acacia-id=\"score\" class=\"tally\" acacia-bind-text=\"points\"></label>\
         </body></html>",
    );

    let label = description
        .element_by_identity("score")
        .expect("the label is found by the name the author gave it");
    assert_eq!(
        label
            .attributes
            .iter()
            .map(|attribute| (attribute.name.as_str(), attribute.role))
            .collect::<Vec<_>>(),
        [
            ("acacia-id", UIAttributeRole::Identity),
            ("class", UIAttributeRole::Authored),
            ("acacia-bind-text", UIAttributeRole::Binding(UIPropertyId::TEXT)),
        ]
    );
    assert!(
        label.attributes.iter().all(|attribute| attribute.declared.is_some()),
        "every one of these is an attribute the engine declares"
    );
    assert_eq!(
        label.attribute("class").map(|class| class.value.as_str()),
        Some("tally")
    );
}

#[test]
fn an_attribute_no_package_declares_is_described_as_undeclared() {
    let description = describe("<html><body><div aria-bogus=\"hi\"></div></body></html>");

    let attribute = element(&description, "div")
        .attribute("aria-bogus")
        .expect("an attribute is described whether or not it is declared");
    assert_eq!(attribute.role, UIAttributeRole::Authored);
    assert_eq!(
        attribute.declared, None,
        "an author is told the engine reads nothing from it"
    );
}

#[test]
fn a_component_describes_its_parameters_and_the_places_it_holds_content() {
    let description = describe(concat!(
        "<html>\n<body>\n",
        "<acacia-component name=\"x-card\">\n",
        "<acacia-param name=\"tone\" default=\"calm\"></acacia-param>\n",
        "<acacia-param name=\"count\" type=\"number\"></acacia-param>\n",
        "<div>\n",
        "<header><slot name=\"head\"></slot></header>\n",
        "<slot></slot>\n",
        "</div>\n",
        "</acacia-component>\n",
        "</body>\n</html>\n"
    ));

    let [card] = description.components() else {
        panic!("the document declares one component");
    };
    assert_eq!(card.name, "x-card");
    assert_eq!(card.range, UISourceRange::new(3, 10));
    assert_eq!(
        card.params
            .iter()
            .map(|param| (
                param.name.as_str(),
                param.value_type,
                param.default.as_deref(),
                param.is_required()
            ))
            .collect::<Vec<_>>(),
        [("tone", "string", Some("calm"), false), ("count", "number", None, true),],
        "a parameter with no default is one every use site has to supply"
    );
    assert_eq!(card.params[0].range, UISourceRange::line(4));
    assert_eq!(
        card.slots
            .iter()
            .map(|slot| (slot.name.as_deref(), slot.range))
            .collect::<Vec<_>>(),
        [(Some("head"), UISourceRange::line(7)), (None, UISourceRange::line(8)),],
        "the default slot is a place like any other, named by nothing"
    );
}

#[test]
fn a_binding_describes_the_facet_it_drives_and_the_identity_it_derives() {
    let description = describe(
        "<html><body>\
         <label acacia-bind-text=\"score\"></label>\
         <input acacia-bind-value=\"score\" acacia-bind-disabled=\"!ready\">\
         </body></html>",
    );

    assert!(description.compiles());
    assert_eq!(
        description
            .bindings()
            .iter()
            .map(|binding| (
                binding.name.as_str(),
                binding.attribute,
                binding.target.clone(),
                binding.kind
            ))
            .collect::<Vec<_>>(),
        [
            (
                "score",
                "acacia-bind-text",
                UIBindingTargetDescription::Property(UIPropertyId::TEXT),
                Some(CompiledBindingKind::Text)
            ),
            (
                "score",
                "acacia-bind-value",
                UIBindingTargetDescription::Property(UIPropertyId::VALUE),
                Some(CompiledBindingKind::Text)
            ),
            (
                "ready",
                "acacia-bind-disabled",
                UIBindingTargetDescription::Property(UIPropertyId::ENABLED),
                Some(CompiledBindingKind::Boolean)
            ),
        ],
        "one name may drive several facets, and each says what it carries"
    );
    assert_eq!(
        description.bindings()[0].id,
        UIBindingId::from_name("score"),
        "the identity is the one a writer addresses the slot by"
    );
    assert_eq!(
        description.bindings()[0].id,
        description.bindings()[1].id,
        "two elements binding one name are driven by one write"
    );
}

#[test]
fn a_binding_an_element_offers_nothing_to_drive_is_described_and_rejected() {
    let description = describe("<html><body><div acacia-bind-checked=\"on\"></div></body></html>");

    let [binding] = description.bindings() else {
        panic!("the div authors one binding");
    };
    assert_eq!(
        binding.target,
        UIBindingTargetDescription::Property(UIPropertyId::CHECKED)
    );
    assert_eq!(
        binding.kind, None,
        "a div has no checked state, so nothing here would be driven"
    );
    assert_eq!(
        description
            .diagnostics()
            .iter()
            .map(|error| error.kind.clone())
            .collect::<Vec<_>>(),
        [UICompileErrorKind::UnbindableTarget {
            attribute: "acacia-bind-checked".to_owned(),
            tag: "div".to_owned(),
        }]
    );
}

#[test]
fn a_diagnostic_covers_the_element_it_is_about() {
    let description = describe(concat!(
        "<html>\n<body>\n",
        "<gizmo class=\"wide\">\n",
        "<span>hi</span>\n",
        "</gizmo>\n",
        "</body>\n</html>\n"
    ));

    let [error] = description.diagnostics() else {
        panic!("one element is undeclared");
    };
    assert_eq!(
        error.range,
        UISourceRange::new(3, 5),
        "a reader is pointed at the whole of what was rejected"
    );
    assert_eq!(error.line(), 3);
    assert_eq!(
        error.to_string(),
        "ui/test.html: lines 3-5: no selected package declares the element <gizmo>"
    );
    assert_eq!(
        element(&description, "span").range,
        UISourceRange::line(4),
        "the span it holds covers its own line alone"
    );
}

#[test]
fn a_rejected_value_and_what_was_expected_are_answered_without_the_message() {
    let description = describe(
        "<html><body>\
         <acacia-component name=\"x-card\">\
         <acacia-param name=\"count\" type=\"tally\"></acacia-param>\
         <div></div>\
         </acacia-component>\
         <x-card></x-card>\
         </body></html>",
    );

    let [error] = description.diagnostics() else {
        panic!("one parameter names no type");
    };
    assert_eq!(error.kind.rejected_value(), Some("tally"));
    assert_eq!(error.kind.expected(), Some("string, number, bool"));
    assert_eq!(
        error.kind.attribute(),
        None,
        "the type is wrong, not the attribute it was written on"
    );
}

#[test]
fn a_diagnostic_names_the_attribute_it_is_about() {
    let description = describe("<html><body><div acacia-id=\"9lives\"></div></body></html>");

    let [error] = description.diagnostics() else {
        panic!("the identity is no identity");
    };
    assert_eq!(error.kind.attribute(), Some("acacia-id"));
    assert_eq!(error.kind.rejected_value(), Some("9lives"));
}

#[test]
fn a_document_that_does_not_compile_is_described_all_the_same() {
    let description = describe("<html><body><div acacia-id=\"card\"><gizmo></gizmo></div></body></html>");

    assert!(!description.compiles());
    assert!(
        description.element_by_identity("card").is_some(),
        "an author still sees what they wrote while the diagnostics say what to fix"
    );
    assert_eq!(
        roles(&description)
            .iter()
            .filter(|(_, role)| *role == UIAuthoredElementRole::Mounted)
            .map(|(tag, _)| *tag)
            .collect::<Vec<_>>(),
        ["div", "gizmo"]
    );
}

#[test]
fn an_element_answers_what_a_binding_can_drive_on_it() {
    let description = describe(concat!(
        "<html><body>",
        "<input type=\"range\"><label>hi</label>",
        "<acacia-list-view aria-multiselectable=\"true\"></acacia-list-view>",
        "</body></html>"
    ));

    let bindable = |tag: &str| element(&description, tag).bindable().into_iter().collect::<Vec<_>>();
    let carries = |tag: &str, target: UIPropertyId| {
        bindable(tag)
            .into_iter()
            .find(|(offered, _)| *offered == target)
            .map(|(_, kind)| kind)
    };

    assert_eq!(
        carries("input", UIPropertyId::VALUE),
        Some(CompiledBindingKind::Number),
        "a range input's value is the number it holds"
    );
    assert_eq!(
        carries("label", UIPropertyId::VALUE),
        None,
        "a label has no value, so nothing offers to drive one"
    );
    assert_eq!(
        carries("acacia-list-view", UIPropertyId::SELECTED_KEYS),
        Some(CompiledBindingKind::CollectionKeys),
        "the authored selection mode decides which keyed binding is offered"
    );
    assert_eq!(carries("acacia-list-view", UIPropertyId::SELECTED_KEY), None);
    assert_eq!(
        bindable("label")
            .into_iter()
            .map(|(target, _)| target)
            .collect::<Vec<_>>(),
        [
            UIPropertyId::TEXT,
            UIPropertyId::ENABLED,
            UIPropertyId::VISIBLE,
            UIPropertyId::CLASS,
            UIPropertyId::KEY_CLAIMS,
        ],
        "what an element offers is answered in property id order"
    );
}

#[test]
fn field_variants_offer_the_same_value_kinds_the_compiler_records() {
    for (tag, markup, expected) in [
        ("input", "<input type=number>", CompiledBindingKind::Number),
        ("input", "<input type=password>", CompiledBindingKind::Text),
        ("input", "<input type=search>", CompiledBindingKind::Text),
        ("textarea", "<textarea></textarea>", CompiledBindingKind::Text),
    ] {
        let description = describe(&format!("<html><body>{markup}</body></html>"));
        assert!(
            element(&description, tag)
                .bindable()
                .contains(&(UIPropertyId::VALUE, expected))
        );
    }
}

#[test]
fn style_binding_describes_role_and_custom_property_targets() {
    let description = describe(concat!(
        r#"<html><body><div style="--depth: 0; --weight: 1" "#,
        r#"acacia-bind-style="--depth: depth; --weight: weight"></div></body></html>"#,
    ));
    assert!(description.compiles());
    let div = element(&description, "div");
    let attr = div
        .attribute("acacia-bind-style")
        .expect("style binding attribute is described");
    assert_eq!(attr.role, UIAttributeRole::StyleBinding);
    assert!(attr.declared.is_some());
    assert_eq!(
        description
            .bindings()
            .iter()
            .map(|binding| (
                binding.name.as_str(),
                binding.attribute,
                binding.target.clone(),
                binding.kind
            ))
            .collect::<Vec<_>>(),
        [
            (
                "depth",
                "acacia-bind-style",
                UIBindingTargetDescription::CustomProperty("--depth".to_owned()),
                Some(CompiledBindingKind::Number),
            ),
            (
                "weight",
                "acacia-bind-style",
                UIBindingTargetDescription::CustomProperty("--weight".to_owned()),
                Some(CompiledBindingKind::Number),
            ),
        ]
    );

    let broken = describe(r#"<html><body><div acacia-bind-style="--depth: depth"></div></body></html>"#);
    assert!(!broken.compiles());
    assert_eq!(broken.bindings().len(), 1);
    assert_eq!(
        broken.bindings()[0].target,
        UIBindingTargetDescription::CustomProperty("--depth".to_owned())
    );
    assert_eq!(broken.bindings()[0].kind, None);
}
