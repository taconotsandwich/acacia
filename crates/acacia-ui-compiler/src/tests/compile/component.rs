//! Components: what a definition declares, and what a use site becomes.

use acacia_ui_core::compiled::{CompiledNodeId, CompiledUiDocument};

use super::{compile, kinds};
use crate::compile::component::ParamType;
use crate::diagnostic::UiCompileErrorKind;

/// A document whose body holds `content`, with `definitions` above it.
fn document(definitions: &str, content: &str) -> String {
    format!("<html><body>{definitions}{content}</body></html>")
}

/// The tag of every element under the root, in document order.
fn tags(document: &CompiledUiDocument) -> Vec<&str> {
    document
        .nodes()
        .iter()
        .enumerate()
        .filter_map(|(index, _)| {
            let id = CompiledNodeId::new(index as u32);
            document
                .element(id)
                .map(|element| document.string(element.tag))
        })
        .collect()
}

/// The text of every text node, in document order.
fn texts(document: &CompiledUiDocument) -> Vec<&str> {
    document
        .nodes()
        .iter()
        .enumerate()
        .filter_map(|(index, _)| document.text(CompiledNodeId::new(index as u32)))
        .collect()
}

/// The elements under the body, in order.
fn body_children(document: &CompiledUiDocument) -> Vec<CompiledNodeId> {
    document.element(document.root()).unwrap().children.clone()
}

const BADGE: &str = "<ui-component name=\"badge\">\
     <ui-param name=\"label\"></ui-param>\
     <span class=\"badge\">$label</span>\
     </ui-component>";

#[test]
fn a_component_expands_into_the_nodes_its_body_declares() {
    let document = compile(&document(
        BADGE,
        "<ui-use component=\"badge\" label=\"ready\"></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(tags(&document), ["body", "span"]);
    assert_eq!(texts(&document), ["ready"]);
    let span = body_children(&document)[0];
    let classes: Vec<&str> = document
        .element(span)
        .unwrap()
        .classes
        .iter()
        .map(|class| document.string(*class))
        .collect();
    assert_eq!(classes, ["badge"], "the body's own attributes come with it");
}

#[test]
fn a_definition_mounts_nothing_of_its_own() {
    let document = compile(&document(BADGE, "<div></div>")).expect("the document compiles");

    assert_eq!(
        tags(&document),
        ["body", "div"],
        "the definition is compiled away, not mounted"
    );
    assert!(document.instances().is_empty(), "nothing was expanded");
}

#[test]
fn every_use_site_stands_in_its_own_instance() {
    let document = compile(&document(
        BADGE,
        "<ui-use component=\"badge\" label=\"one\"></ui-use>\
         <ui-use component=\"badge\" label=\"two\"></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(texts(&document), ["one", "two"]);
    let spans = body_children(&document);
    assert_eq!(spans.len(), 2);
    let first = document.instance_path(spans[0]);
    let second = document.instance_path(spans[1]);
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 1);
    assert_ne!(
        first, second,
        "two copies of one authored element are told apart by their path"
    );
    for path in [first, second] {
        let instance = document.instance(path[0]).expect("the instance resolves");
        assert_eq!(document.string(instance.component), "badge");
        assert_eq!(instance.parent, None, "both were used at document scope");
    }
}

#[test]
fn a_nested_instance_extends_the_path_of_the_one_it_stands_in() {
    let outer = "<ui-component name=\"card\">\
         <ui-param name=\"title\"></ui-param>\
         <div><ui-use component=\"badge\" label=\"$title\"></ui-use></div>\
         </ui-component>";
    let document = compile(&document(
        &format!("{BADGE}{outer}"),
        "<ui-use component=\"card\" title=\"deep\"></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(tags(&document), ["body", "div", "span"]);
    assert_eq!(texts(&document), ["deep"], "the argument passes through");
    let div = body_children(&document)[0];
    let span = document.element(div).unwrap().children[0];
    let outer_path = document.instance_path(div);
    let inner_path = document.instance_path(span);
    assert_eq!(outer_path.len(), 1);
    assert_eq!(inner_path.len(), 2);
    assert_eq!(
        inner_path[0], outer_path[0],
        "the inner path is the outer one extended"
    );
    let inner = document.instance(inner_path[1]).expect("it resolves");
    assert_eq!(document.string(inner.component), "badge");
    assert_eq!(inner.parent, Some(outer_path[0]));
}

#[test]
fn a_parameter_falls_back_to_the_default_it_declares() {
    let definition = "<ui-component name=\"badge\">\
         <ui-param name=\"label\" default=\"none\"></ui-param>\
         <span>$label</span>\
         </ui-component>";
    let document = compile(&document(
        definition,
        "<ui-use component=\"badge\"></ui-use><ui-use component=\"badge\" label=\"set\"></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(texts(&document), ["none", "set"]);
}

#[test]
fn a_parameter_without_a_default_must_be_passed() {
    let errors = compile(&document(BADGE, "<ui-use component=\"badge\"></ui-use>"))
        .expect_err("label is required");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::MissingComponentArgument {
            component: "badge".to_owned(),
            name: "label".to_owned(),
        }]
    );
}

#[test]
fn a_typed_parameter_rejects_a_value_it_does_not_accept() {
    let definition = "<ui-component name=\"gauge\">\
         <ui-param name=\"level\" type=\"number\"></ui-param>\
         <span>$level</span>\
         </ui-component>";
    let errors = compile(&document(
        definition,
        "<ui-use component=\"gauge\" level=\"high\"></ui-use>",
    ))
    .expect_err("high is not a number");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::InvalidComponentArgument {
            name: "level".to_owned(),
            expected: "number",
            value: "high".to_owned(),
        }]
    );
}

#[test]
fn a_declared_default_is_checked_against_its_own_type() {
    let definition = "<ui-component name=\"gauge\">\
         <ui-param name=\"on\" type=\"bool\" default=\"maybe\"></ui-param>\
         <span>$on</span>\
         </ui-component>";
    let errors = compile(&document(definition, "<div></div>")).expect_err("maybe is not a bool");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::InvalidComponentArgument {
            name: "on".to_owned(),
            expected: "bool",
            value: "maybe".to_owned(),
        }]
    );
}

#[test]
fn a_parameter_type_that_does_not_exist_lists_the_ones_that_do() {
    let definition = "<ui-component name=\"gauge\">\
         <ui-param name=\"level\" type=\"colour\"></ui-param>\
         <span>$level</span>\
         </ui-component>";
    let errors = compile(&document(definition, "<div></div>")).expect_err("colour is no type");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownComponentParamType {
            name: "level".to_owned(),
            value: "colour".to_owned(),
            available: ParamType::NAMES,
        }]
    );
}

#[test]
fn an_argument_the_component_does_not_declare_is_rejected() {
    let errors = compile(&document(
        BADGE,
        "<ui-use component=\"badge\" label=\"a\" colour=\"red\"></ui-use>",
    ))
    .expect_err("colour is not a parameter");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownComponentArgument {
            component: "badge".to_owned(),
            name: "colour".to_owned(),
        }]
    );
}

#[test]
fn a_component_that_reaches_itself_is_rejected() {
    let definition = "<ui-component name=\"loop\">\
         <div><ui-use component=\"loop\"></ui-use></div>\
         </ui-component>";
    let errors = compile(&document(
        definition,
        "<ui-use component=\"loop\"></ui-use>",
    ))
    .expect_err("the component recurses");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::RecursiveComponent {
            name: "loop".to_owned()
        }]
    );
}

#[test]
fn two_components_that_reach_each_other_are_rejected() {
    let definitions =
        "<ui-component name=\"one\"><div><ui-use component=\"two\"></ui-use></div></ui-component>\
         <ui-component name=\"two\"><div><ui-use component=\"one\"></ui-use></div></ui-component>";
    let errors = compile(&document(
        definitions,
        "<ui-use component=\"one\"></ui-use>",
    ))
    .expect_err("the pair recurses");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::RecursiveComponent {
            name: "one".to_owned()
        }]
    );
}

#[test]
fn a_use_of_a_component_no_one_declared_is_rejected() {
    let errors = compile(&document("", "<ui-use component=\"badge\"></ui-use>"))
        .expect_err("badge is undeclared");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownComponent {
            name: "badge".to_owned()
        }]
    );
}

#[test]
fn one_name_declares_one_component() {
    let errors = compile(&document(
        &format!("{BADGE}{BADGE}"),
        "<ui-use component=\"badge\" label=\"a\"></ui-use>",
    ))
    .expect_err("badge is declared twice");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::DuplicateComponent {
            name: "badge".to_owned()
        }]
    );
}

#[test]
fn a_definition_without_a_name_is_rejected() {
    let errors = compile(&document(
        "<ui-component><div></div></ui-component>",
        "<div></div>",
    ))
    .expect_err("the definition has no name");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::MissingComponentName {
            tag: "ui-component".to_owned(),
            attribute: "name".to_owned(),
        }]
    );
}

#[test]
fn a_use_without_a_component_is_rejected() {
    let errors =
        compile(&document("", "<ui-use></ui-use>")).expect_err("the use names no component");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::MissingComponentName {
            tag: "ui-use".to_owned(),
            attribute: "component".to_owned(),
        }]
    );
}

#[test]
fn a_parameter_written_outside_a_component_is_rejected() {
    let errors = compile(&document("", "<ui-param name=\"stray\"></ui-param>"))
        .expect_err("the parameter has no component");

    assert_eq!(kinds(&errors), [UiCompileErrorKind::ParamOutsideComponent]);
}

#[test]
fn a_parameter_left_unclosed_is_rejected_rather_than_swallowing_the_body() {
    let definition = "<ui-component name=\"badge\">\
         <ui-param name=\"label\">\
         <span>$label</span>\
         </ui-component>";
    let errors =
        compile(&document(definition, "<div></div>")).expect_err("the parameter holds the body");

    assert_eq!(kinds(&errors), [UiCompileErrorKind::ParamHoldsContent]);
}

#[test]
fn a_reference_to_no_declared_parameter_is_rejected() {
    let definition = "<ui-component name=\"badge\">\
         <ui-param name=\"label\"></ui-param>\
         <span>$labell</span>\
         </ui-component>";
    let errors = compile(&document(
        definition,
        "<ui-use component=\"badge\" label=\"a\"></ui-use>",
    ))
    .expect_err("labell is a typo");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownComponentParam {
            name: "labell".to_owned()
        }]
    );
}

#[test]
fn a_parameter_name_a_reference_could_not_end_is_rejected() {
    let definition = "<ui-component name=\"badge\">\
         <ui-param name=\"text-tone\"></ui-param>\
         <span>$text-tone</span>\
         </ui-component>";
    let errors = compile(&document(definition, "<div></div>")).expect_err("the name holds a '-'");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::InvalidComponentParamName {
            value: "text-tone".to_owned()
        }]
    );
}

#[test]
fn a_reference_ends_where_its_name_does() {
    let definition = "<ui-component name=\"badge\">\
         <ui-param name=\"tone\"></ui-param>\
         <span class=\"$tone-badge\">$tone_or_not</span>\
         </ui-component>";
    let errors = compile(&document(
        definition,
        "<ui-use component=\"badge\" tone=\"warn\"></ui-use>",
    ))
    .expect_err("tone_or_not is its own name");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownComponentParam {
            name: "tone_or_not".to_owned()
        }],
        "'-' ends a reference and '_' does not"
    );
}

#[test]
fn a_dollar_outside_a_component_is_the_text_the_author_wrote() {
    let document =
        compile(&document("", "<label>$5 and $ and $x</label>")).expect("the document compiles");

    assert_eq!(texts(&document), ["$5 and $ and $x"]);
}

#[test]
fn a_dollar_a_component_cannot_read_as_a_parameter_stays_text() {
    let definition = "<ui-component name=\"price\">\
         <ui-param name=\"amount\"></ui-param>\
         <label>$5 for $amount</label>\
         </ui-component>";
    let document = compile(&document(
        definition,
        "<ui-use component=\"price\" amount=\"two\"></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(texts(&document), ["$5 for two"]);
}

#[test]
fn a_component_instance_holds_no_content_of_its_own() {
    let errors = compile(&document(
        BADGE,
        "<ui-use component=\"badge\" label=\"a\"><div></div></ui-use>",
    ))
    .expect_err("the instance has nowhere to put content");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::ComponentInstanceContent]
    );
}

#[test]
fn a_parameter_reaches_an_attribute_as_well_as_text() {
    let definition = "<ui-component name=\"badge\">\
         <ui-param name=\"tone\"></ui-param>\
         <span class=\"badge $tone\" data-action=\"$tone-pressed\"></span>\
         </ui-component>";
    let document = compile(&document(
        definition,
        "<ui-use component=\"badge\" tone=\"warn\"></ui-use>",
    ))
    .expect("the document compiles");

    let span = body_children(&document)[0];
    let element = document.element(span).expect("the span is an element");
    let classes: Vec<&str> = element
        .classes
        .iter()
        .map(|class| document.string(*class))
        .collect();
    assert_eq!(classes, ["badge", "warn"]);
    assert_eq!(document.string(element.attributes[0].value), "warn-pressed");
}

#[test]
fn an_expanded_node_keeps_the_line_its_body_was_authored_on() {
    let markup = "<html>\n<body>\n<ui-component name=\"badge\">\n<span>hi</span>\n</ui-component>\n<ui-use component=\"badge\"></ui-use>\n</body>\n</html>\n";
    let document = compile(markup).expect("the document compiles");

    let span = body_children(&document)[0];
    assert_eq!(
        document.source().line(span),
        Some(4),
        "provenance is where the author wrote it, not where it was used"
    );
    let instance = document.instance_path(span)[0];
    assert_eq!(
        document.instance(instance).unwrap().line,
        6,
        "the instance remembers the use site"
    );
}
