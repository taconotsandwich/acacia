//! Components: what a definition declares, and what a use site becomes.

use super::{body_children, compile, document, kinds, tags, texts};
use crate::compile::component::ParamType;
use crate::diagnostic::UICompileErrorKind;

const BADGE: &str = "<acacia-component name=\"x-badge\">\
     <acacia-param name=\"label\"></acacia-param>\
     <span class=\"badge\">$label</span>\
     </acacia-component>";

#[test]
fn a_component_expands_into_the_nodes_its_body_declares() {
    let document = compile(&document(BADGE, "<x-badge label=\"ready\"></x-badge>")).expect("the document compiles");

    assert_eq!(tags(&document), ["html", "body", "span"]);
    assert_eq!(texts(&document), ["ready"]);
    let span = body_children(&document)[0];
    assert_eq!(
        document.element(span).unwrap().classes,
        ["badge"],
        "the body's own attributes come with it"
    );
    let inst_ref = document
        .node(span)
        .unwrap()
        .instance
        .as_ref()
        .expect("expanded component node carries NodeInstance provenance");
    assert!(inst_ref.is_root);
    assert_eq!(inst_ref.instance_root, span);
    assert_eq!(inst_ref.source_path, "ui/test.html#x-badge");
    let text_child = document.element(span).unwrap().children[0];
    let child_inst_ref = document
        .node(text_child)
        .unwrap()
        .instance
        .as_ref()
        .expect("descendant carries NodeInstanceSource provenance");
    assert!(!child_inst_ref.is_root);
    assert_eq!(child_inst_ref.instance_root, span);
    assert_eq!(
        text_child,
        acacia_node::remap_descendant_id(child_inst_ref.instance_root, child_inst_ref.source_node)
    );
}

#[test]
fn a_definition_mounts_nothing_of_its_own() {
    let document = compile(&document(BADGE, "<div></div>")).expect("the document compiles");

    assert_eq!(
        tags(&document),
        ["html", "body", "div"],
        "the definition is compiled away, not mounted"
    );
    assert!(document.instances.is_empty(), "nothing was expanded");
}

#[test]
fn every_use_site_stands_in_its_own_instance() {
    let document = compile(&document(
        BADGE,
        "<x-badge label=\"one\"></x-badge>\
         <x-badge label=\"two\"></x-badge>",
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
        assert_eq!(instance.component, "x-badge");
        assert_eq!(instance.parent, None, "both were used at document scope");
    }
}

#[test]
fn a_nested_instance_extends_the_path_of_the_one_it_stands_in() {
    let outer = "<acacia-component name=\"x-card\">\
         <acacia-param name=\"title\"></acacia-param>\
         <div><x-badge label=\"$title\"></x-badge></div>\
         </acacia-component>";
    let document = compile(&document(
        &format!("{BADGE}{outer}"),
        "<x-card title=\"deep\"></x-card>",
    ))
    .expect("the document compiles");

    assert_eq!(tags(&document), ["html", "body", "div", "span"]);
    assert_eq!(texts(&document), ["deep"], "the argument passes through");
    let div = body_children(&document)[0];
    let span = document.element(div).unwrap().children[0];
    let outer_path = document.instance_path(div);
    let inner_path = document.instance_path(span);
    assert_eq!(outer_path.len(), 1);
    assert_eq!(inner_path.len(), 2);
    assert_eq!(inner_path[0], outer_path[0], "the inner path is the outer one extended");
    let inner = document.instance(inner_path[1]).expect("it resolves");
    assert_eq!(inner.component, "x-badge");
    assert_eq!(inner.parent, Some(outer_path[0]));
}

#[test]
fn a_parameter_falls_back_to_the_default_it_declares() {
    let definition = "<acacia-component name=\"x-badge\">\
         <acacia-param name=\"label\" default=\"none\"></acacia-param>\
         <span>$label</span>\
         </acacia-component>";
    let document = compile(&document(
        definition,
        "<x-badge></x-badge><x-badge label=\"set\"></x-badge>",
    ))
    .expect("the document compiles");

    assert_eq!(texts(&document), ["none", "set"]);
}

#[test]
fn a_parameter_without_a_default_must_be_passed() {
    let errors = compile(&document(BADGE, "<x-badge></x-badge>")).expect_err("label is required");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::MissingComponentArgument {
            component: "x-badge".to_owned(),
            name: "label".to_owned(),
        }]
    );
}

#[test]
fn a_typed_parameter_rejects_a_value_it_does_not_accept() {
    let definition = "<acacia-component name=\"x-gauge\">\
         <acacia-param name=\"level\" type=\"number\"></acacia-param>\
         <span>$level</span>\
         </acacia-component>";
    let errors =
        compile(&document(definition, "<x-gauge level=\"high\"></x-gauge>")).expect_err("high is not a number");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::InvalidComponentArgument {
            name: "level".to_owned(),
            expected: "number",
            value: "high".to_owned(),
        }]
    );
}

#[test]
fn a_declared_default_is_checked_against_its_own_type() {
    let definition = "<acacia-component name=\"x-gauge\">\
         <acacia-param name=\"on\" type=\"bool\" default=\"maybe\"></acacia-param>\
         <span>$on</span>\
         </acacia-component>";
    let errors = compile(&document(definition, "<div></div>")).expect_err("maybe is not a bool");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::InvalidComponentArgument {
            name: "on".to_owned(),
            expected: "bool",
            value: "maybe".to_owned(),
        }]
    );
}

#[test]
fn a_parameter_type_that_does_not_exist_lists_the_ones_that_do() {
    let definition = "<acacia-component name=\"x-gauge\">\
         <acacia-param name=\"level\" type=\"colour\"></acacia-param>\
         <span>$level</span>\
         </acacia-component>";
    let errors = compile(&document(definition, "<div></div>")).expect_err("colour is no type");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::UnknownComponentParamType {
            name: "level".to_owned(),
            value: "colour".to_owned(),
            available: ParamType::NAMES,
        }]
    );
}

#[test]
fn an_argument_the_component_does_not_declare_is_rejected() {
    let errors = compile(&document(BADGE, "<x-badge label=\"a\" colour=\"red\"></x-badge>"))
        .expect_err("colour is not a parameter");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::UnknownComponentArgument {
            component: "x-badge".to_owned(),
            name: "colour".to_owned(),
        }]
    );
}

#[test]
fn a_component_that_reaches_itself_is_rejected() {
    let definition = "<acacia-component name=\"x-loop\">\
         <div><x-loop></x-loop></div>\
         </acacia-component>";
    let errors = compile(&document(definition, "<x-loop></x-loop>")).expect_err("the component recurses");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::RecursiveComponent {
            name: "x-loop".to_owned()
        }]
    );
}

#[test]
fn two_components_that_reach_each_other_are_rejected() {
    let definitions = "<acacia-component name=\"x-one\"><div><x-two></x-two></div></acacia-component>\
         <acacia-component name=\"x-two\"><div><x-one></x-one></div></acacia-component>";
    let errors = compile(&document(definitions, "<x-one></x-one>")).expect_err("the pair recurses");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::RecursiveComponent {
            name: "x-one".to_owned()
        }]
    );
}

#[test]
fn a_use_of_a_component_no_one_declared_is_rejected() {
    let errors = compile(&document("", "<x-badge></x-badge>")).expect_err("badge is undeclared");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::UnknownElement {
            tag: "x-badge".to_owned()
        }]
    );
}

#[test]
fn one_name_declares_one_component() {
    let errors = compile(&document(&format!("{BADGE}{BADGE}"), "<x-badge label=\"a\"></x-badge>"))
        .expect_err("badge is declared twice");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::DuplicateComponent {
            name: "x-badge".to_owned()
        }]
    );
}

#[test]
fn a_definition_without_a_name_is_rejected() {
    let errors = compile(&document(
        "<acacia-component><div></div></acacia-component>",
        "<div></div>",
    ))
    .expect_err("the definition has no name");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::MissingComponentName {
            tag: "acacia-component".to_owned(),
            attribute: "name".to_owned(),
        }]
    );
}

#[test]
fn legacy_component_tags_and_invalid_component_names_are_rejected() {
    // legacy-rejected-in-test: old component syntax tags must fail as UnknownElement
    for legacy in [
        "<ui-component name=\"x-badge\"><div></div></ui-component>", // legacy-rejected-in-test
        "<ui-param name=\"label\"></ui-param>",                      // legacy-rejected-in-test
        "<ui-use component=\"x-badge\"></ui-use>",                   // legacy-rejected-in-test
        "<ui-fill><div></div></ui-fill>",                            // legacy-rejected-in-test
    ] {
        let errors = compile(&document("", legacy)).expect_err("legacy tag is rejected");
        assert!(
            matches!(kinds(&errors)[0], UICompileErrorKind::UnknownElement { .. }),
            "expected UnknownElement for {legacy}, got {:?}",
            kinds(&errors)
        );
    }

    for bad_name in ["badge", "acacia-badge"] {
        let markup = format!("<acacia-component name=\"{bad_name}\"><div></div></acacia-component>");
        let errors =
            compile(&document(&markup, "<div></div>")).expect_err("component name violates custom-element rules");
        assert_eq!(
            kinds(&errors),
            [UICompileErrorKind::InvalidComponentName {
                attribute: "name".to_owned(),
                value: bad_name.to_owned(),
            }]
        );
    }
}

#[test]
fn a_parameter_written_outside_a_component_is_rejected() {
    let errors = compile(&document("", "<acacia-param name=\"stray\"></acacia-param>"))
        .expect_err("the parameter has no component");

    assert_eq!(kinds(&errors), [UICompileErrorKind::ParamOutsideComponent]);
}

#[test]
fn a_parameter_left_unclosed_is_rejected_rather_than_swallowing_the_body() {
    let definition = "<acacia-component name=\"x-badge\">\
         <acacia-param name=\"label\">\
         <span>$label</span>\
         </acacia-component>";
    let errors = compile(&document(definition, "<div></div>")).expect_err("the parameter holds the body");

    assert_eq!(kinds(&errors), [UICompileErrorKind::ParamHoldsContent]);
}

#[test]
fn a_reference_to_no_declared_parameter_is_rejected() {
    let definition = "<acacia-component name=\"x-badge\">\
         <acacia-param name=\"label\"></acacia-param>\
         <span>$labell</span>\
         </acacia-component>";
    let errors = compile(&document(definition, "<x-badge label=\"a\"></x-badge>")).expect_err("labell is a typo");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::UnknownComponentParam {
            name: "labell".to_owned()
        }]
    );
}

#[test]
fn a_parameter_name_a_reference_could_not_end_is_rejected() {
    let definition = "<acacia-component name=\"x-badge\">\
         <acacia-param name=\"text-tone\"></acacia-param>\
         <span>$text-tone</span>\
         </acacia-component>";
    let errors = compile(&document(definition, "<div></div>")).expect_err("the name holds a '-'");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::InvalidComponentParamName {
            value: "text-tone".to_owned()
        }]
    );
}

#[test]
fn a_reference_ends_where_its_name_does() {
    let definition = "<acacia-component name=\"x-badge\">\
         <acacia-param name=\"tone\"></acacia-param>\
         <span class=\"$tone-badge\">$tone_or_not</span>\
         </acacia-component>";
    let errors =
        compile(&document(definition, "<x-badge tone=\"warn\"></x-badge>")).expect_err("tone_or_not is its own name");

    assert_eq!(
        kinds(&errors),
        [UICompileErrorKind::UnknownComponentParam {
            name: "tone_or_not".to_owned()
        }],
        "'-' ends a reference and '_' does not"
    );
}

#[test]
fn a_dollar_outside_a_component_is_the_text_the_author_wrote() {
    let document = compile(&document("", "<label>$5 and $ and $x</label>")).expect("the document compiles");

    assert_eq!(texts(&document), ["$5 and $ and $x"]);
}

#[test]
fn a_dollar_a_component_cannot_read_as_a_parameter_stays_text() {
    let definition = "<acacia-component name=\"x-price\">\
         <acacia-param name=\"amount\"></acacia-param>\
         <label>$5 for $amount</label>\
         </acacia-component>";
    let document = compile(&document(definition, "<x-price amount=\"two\"></x-price>")).expect("the document compiles");

    assert_eq!(texts(&document), ["$5 for two"]);
}

#[test]
fn a_parameter_reaches_an_attribute_as_well_as_text() {
    let definition = "<acacia-component name=\"x-badge\">\
         <acacia-param name=\"tone\"></acacia-param>\
         <span class=\"badge $tone\" command=\"--$tone-pressed\"></span>\
         </acacia-component>";
    let document = compile(&document(definition, "<x-badge tone=\"warn\"></x-badge>")).expect("the document compiles");

    let span = body_children(&document)[0];
    let element = document.element(span).expect("the span is an element");
    assert_eq!(element.classes, ["badge", "warn"]);
    assert_eq!(element.attributes[0].1, "--warn-pressed");
}

#[test]
fn an_expanded_node_keeps_the_line_its_body_was_authored_on() {
    let markup = "<html>\n<body>\n<acacia-component name=\"x-badge\">\n<span>hi</span>\n</acacia-component>\n<x-badge></x-badge>\n</body>\n</html>\n";
    let document = compile(markup).expect("the document compiles");

    let span = body_children(&document)
        .into_iter()
        .find(|&child| document.element(child).is_some())
        .unwrap();
    assert_eq!(
        document.source_line(span),
        Some(4),
        "provenance is where the author wrote it, not where it was used"
    );
    let instance = document.instance_path(span)[0];
    assert_eq!(
        document.instance(instance).unwrap().source.line,
        6,
        "the instance remembers the use site"
    );
}

#[test]
fn a_use_site_carries_the_authoring_identity_every_element_carries() {
    let document = compile(&document(
        BADGE,
        "<x-badge acacia-id=\"badge-use\" label=\"ready\"></x-badge>",
    ))
    .expect("a use site may name itself the way every other authored element does");

    assert_eq!(tags(&document), ["html", "body", "span"]);
    let span = body_children(&document)[0];
    let element = document.element(span).expect("the span is an element");
    assert!(
        element.local_id.is_none(),
        "the site's own name is authoring's, and is not copied onto what it expands into"
    );
}

#[test]
fn a_use_site_still_rejects_an_argument_the_component_never_declared() {
    let errors = compile(&document(BADGE, "<x-badge label=\"ready\" caption=\"no\"></x-badge>"))
        .expect_err("an argument no parameter accepts is still rejected");

    assert!(
        kinds(&errors).iter().any(|kind| matches!(
            kind,
            UICompileErrorKind::UnknownComponentArgument { name, .. } if name == "caption"
        )),
        "only the identity is exempt, not every unknown attribute: {:?}",
        kinds(&errors)
    );
}
