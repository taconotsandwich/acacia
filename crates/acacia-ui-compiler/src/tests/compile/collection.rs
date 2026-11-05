//! Item templates: what one record looks like, and which element repeats it.

use acacia_ui_api::{UiCollectionFieldId, UiCollectionId};
use acacia_ui_core::compiled::{
    CompiledBindingKind, CompiledBindingTarget, CompiledItemSource, CompiledUiDocument,
};

use super::{body_children, compile, document, kinds};
use crate::diagnostic::UiCompileErrorKind;

/// A template whose root carries a key and whose label reads a field.
const ROW: &str = "<ui-template name=\"row\">\
     <div data-item-key=\"$key\" class=\"row\">\
     <label data-bind-text=\"$item.label\"></label>\
     </div>\
     </ui-template>";

/// The element that repeats `ROW`.
const LIST: &str = "<div data-items=\"rows\" data-item-template=\"row\"></div>";

#[test]
fn virtual_list_configuration_is_typed_and_rejects_invalid_extents() {
    use acacia_ui_core::compiled::collection::CompiledListLayout;
    let markup = |attributes: &str| {
        document(
            ROW,
            &format!(
                "<list-view data-items=\"rows\" data-item-template=\"row\" {attributes}></list-view>"
            ),
        )
    };
    let compiled = compile(&markup("item-height=\"32\" overscan=\"3\"")).unwrap();
    assert_eq!(
        compiled.collection_views()[0].layout,
        Some(CompiledListLayout::Fixed {
            height: 32.0,
            overscan: 3
        })
    );
    assert_eq!(
        CompiledUiDocument::from_bytes(&compiled.to_bytes())
            .unwrap()
            .collection_views(),
        compiled.collection_views()
    );
    for attributes in [
        "item-height=\"0\"",
        "item-height=\"NaN\"",
        "item-height=\"-3\"",
        "estimated-item-height=\"inf\"",
        "overscan=\"-1\"",
        "item-height=\"20\" estimated-item-height=\"30\"",
    ] {
        assert!(compile(&markup(attributes)).is_err(), "{attributes}");
    }
}

#[test]
fn template_local_ids_are_scoped_to_their_definition() {
    let compiled = compile(&document(
        "<ui-template name=\"a\"><div data-item-key=\"$key\" data-acacia-id=\"row\"></div></ui-template><ui-template name=\"b\"><div data-item-key=\"$key\" data-acacia-id=\"row\"></div></ui-template>",
        "<div data-acacia-id=\"row\"></div>",
    )).expect("each template and the document have their own identity scope");
    assert!(CompiledUiDocument::from_bytes(&compiled.to_bytes()).is_ok());
}

/// The sources every binding of `compiled` reads, in compiled order.
fn sources(compiled: &CompiledUiDocument) -> Vec<CompiledItemSource> {
    compiled
        .item_bindings()
        .iter()
        .map(|binding| binding.source)
        .collect()
}

#[test]
fn a_template_compiles_once_where_the_document_root_does_not_reach_it() {
    let compiled = compile(&document(ROW, LIST)).expect("the document compiles");

    let template = compiled.item_templates()[0];
    assert_eq!(compiled.string(template.name), "row");
    assert_eq!(
        compiled.node(template.root).unwrap().parent,
        None,
        "a template is copied per record, never walked to from the root"
    );
    assert_eq!(
        compiled.string(compiled.element(template.root).unwrap().tag),
        "div"
    );

    let view = compiled.collection_views()[0];
    assert_eq!(view.element, body_children(&compiled)[0]);
    assert_eq!(view.collection, UiCollectionId::from_name("rows"));
    assert_eq!(compiled.string(view.name), "rows");
    assert_eq!(view.template, 0);
    assert!(
        compiled.element(view.element).unwrap().children.is_empty(),
        "the projection mounts the copies; the authored element holds none"
    );
}

#[test]
fn a_template_binding_reads_a_field_a_key_or_a_position() {
    let markup = "<ui-template name=\"row\">\
         <div data-item-key=\"$key\" data-bind-class=\"$key\">\
         <label data-bind-text=\"$item.label\"></label>\
         <span data-bind-text=\"$index\"></span>\
         </div>\
         </ui-template>";
    let compiled = compile(&document(markup, LIST)).expect("the document compiles");

    let label = UiCollectionFieldId::from_name("label");
    assert_eq!(
        sources(&compiled),
        [
            CompiledItemSource::Field(label),
            CompiledItemSource::Index,
            CompiledItemSource::Key,
        ],
        "a binding is recorded once the element that carries it is compiled"
    );
    assert!(
        compiled
            .item_bindings()
            .iter()
            .all(|binding| binding.template == 0)
    );

    let field = compiled.collection_fields()[0];
    assert_eq!(field.id, label);
    assert_eq!(compiled.string(field.name), "label");
    assert_eq!(field.kind, CompiledBindingKind::Text);
    let root = compiled.item_bindings()[2];
    assert_eq!(root.target, CompiledBindingTarget::Class);
    assert_eq!(root.element, compiled.item_templates()[0].root);
}

#[test]
fn one_field_carries_one_kind_across_every_template_that_reads_it() {
    let markup = "<ui-template name=\"row\">\
         <div data-item-key=\"$key\">\
         <label data-bind-text=\"$item.label\"></label>\
         <toggle data-bind-checked=\"$item.label\"></toggle>\
         </div>\
         </ui-template>";
    let errors = compile(&document(markup, LIST)).expect_err("one name cannot carry two kinds");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::ConflictingItemFieldKind {
            name: "label".to_owned(),
            carries: "text",
            bound: "boolean",
        }]
    );
}

#[test]
fn a_source_that_does_not_carry_what_the_target_holds_is_refused() {
    let markup = "<ui-template name=\"row\">\
         <div data-item-key=\"$key\">\
         <slider data-bind-value=\"$key\"></slider>\
         </div>\
         </ui-template>";
    let errors = compile(&document(markup, LIST)).expect_err("a key is not a number");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnreadableItemSource {
            attribute: "data-bind-value".to_owned(),
            value: "$key".to_owned(),
            carries: "number",
        }]
    );
}

#[test]
fn a_declared_slot_name_inside_a_template_is_refused() {
    let markup = "<ui-template name=\"row\">\
         <div data-item-key=\"$key\">\
         <label data-bind-text=\"title\"></label>\
         </div>\
         </ui-template>";
    let errors = compile(&document(markup, LIST)).expect_err("a template reads the record");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::BindingNameInsideTemplate {
            attribute: "data-bind-text".to_owned(),
            value: "title".to_owned(),
        }]
    );
}

#[test]
fn a_record_reference_outside_a_template_is_refused() {
    let errors = compile(&document(
        ROW,
        "<label data-bind-text=\"$item.label\"></label>",
    ))
    .expect_err("nothing outside a template is projected from a record");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::ItemReferenceOutsideTemplate {
            attribute: "data-bind-text".to_owned(),
            value: "$item.label".to_owned(),
        }]
    );
}

#[test]
fn an_unknown_reference_says_what_a_template_can_read() {
    let markup = "<ui-template name=\"row\">\
         <div data-item-key=\"$key\">\
         <label data-bind-text=\"$row\"></label>\
         </div>\
         </ui-template>";
    let errors = compile(&document(markup, LIST)).expect_err("$row reads nothing");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownItemReference {
            attribute: "data-bind-text".to_owned(),
            value: "$row".to_owned(),
        }]
    );
}

#[test]
fn the_two_collection_attributes_are_one_statement() {
    let items = compile(&document(ROW, "<div data-items=\"rows\"></div>"))
        .expect_err("a collection with no template says nothing about a record");
    assert_eq!(kinds(&items), [UiCompileErrorKind::MissingItemTemplate]);

    let template = compile(&document(ROW, "<div data-item-template=\"row\"></div>"))
        .expect_err("a template with no collection repeats nothing");
    assert_eq!(kinds(&template), [UiCompileErrorKind::MissingItems]);
}

#[test]
fn an_element_cannot_repeat_a_template_no_document_declares() {
    let errors = compile(&document(
        ROW,
        "<div data-items=\"rows\" data-item-template=\"card\"></div>",
    ))
    .expect_err("card is declared nowhere");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownItemTemplate {
            name: "card".to_owned()
        }]
    );
}

#[test]
fn a_template_states_its_identity_on_its_root_and_only_there() {
    let missing = compile(&document(
        "<ui-template name=\"row\"><div><label></label></div></ui-template>",
        LIST,
    ))
    .expect_err("a record needs a key");
    assert_eq!(
        kinds(&missing),
        [UiCompileErrorKind::MissingItemKey {
            name: "row".to_owned()
        }]
    );

    let inner = compile(&document(
        "<ui-template name=\"row\">\
         <div data-item-key=\"$key\">\
         <label data-item-key=\"$key\"></label>\
         </div>\
         </ui-template>",
        LIST,
    ))
    .expect_err("only the root stands for a record");
    assert_eq!(kinds(&inner), [UiCompileErrorKind::ItemKeyOutsideTemplate]);

    let outside = compile(&document(ROW, "<div data-item-key=\"$key\"></div>"))
        .expect_err("nothing outside a template stands for a record");
    assert_eq!(
        kinds(&outside),
        [UiCompileErrorKind::ItemKeyOutsideTemplate]
    );
}

#[test]
fn a_template_holds_exactly_the_one_element_a_record_is_projected_as() {
    let empty = compile(&document("<ui-template name=\"row\"></ui-template>", LIST))
        .expect_err("a template with no element projects nothing");
    assert_eq!(
        kinds(&empty),
        [
            UiCompileErrorKind::EmptyItemTemplate {
                name: "row".to_owned()
            },
            UiCompileErrorKind::UnknownItemTemplate {
                name: "row".to_owned()
            },
        ]
    );

    let many = compile(&document(
        "<ui-template name=\"row\">\
         <div data-item-key=\"$key\"></div>\
         <div data-item-key=\"$key\"></div>\
         </ui-template>",
        LIST,
    ))
    .expect_err("a record is one element, not two");
    assert_eq!(
        kinds(&many),
        [
            UiCompileErrorKind::ItemTemplateHoldsMany {
                name: "row".to_owned(),
                count: 2,
            },
            UiCompileErrorKind::UnknownItemTemplate {
                name: "row".to_owned()
            },
        ]
    );
}

#[test]
fn a_template_does_not_project_a_collection_of_its_own() {
    let markup = "<ui-template name=\"row\">\
         <div data-item-key=\"$key\" data-items=\"inner\" data-item-template=\"row\"></div>\
         </ui-template>";
    let errors = compile(&document(markup, LIST)).expect_err("a template repeats nothing itself");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::CollectionInsideTemplate]
    );
}

#[test]
fn a_collection_name_must_be_an_identity() {
    let errors = compile(&document(
        ROW,
        "<div data-items=\"rows!\" data-item-template=\"row\"></div>",
    ))
    .expect_err("a name derives an identity");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::InvalidCollectionName {
            value: "rows!".to_owned()
        }]
    );
}

#[test]
fn a_template_is_declared_once() {
    let errors = compile(&document(
        "<ui-template name=\"row\"><div data-item-key=\"$key\"></div></ui-template>\
         <ui-template name=\"row\"><span data-item-key=\"$key\"></span></ui-template>",
        LIST,
    ))
    .expect_err("one name is one template");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::DuplicateItemTemplate {
            name: "row".to_owned()
        }]
    );
}
