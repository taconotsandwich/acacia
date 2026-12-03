//! Slots: where a component holds content, and what a use site puts there.

use super::{body_children, compile, document, kinds, tags, texts};
use crate::diagnostic::UiCompileErrorKind;

/// A component with one unnamed slot.
const CARD: &str = "<ui-component name=\"card\">\
     <div class=\"card\"><slot></slot></div>\
     </ui-component>";

/// A component with a named slot and a default one.
const PANEL: &str = "<ui-component name=\"panel\">\
     <div class=\"panel\">\
     <header><slot name=\"head\"></slot></header>\
     <section><slot></slot></section>\
     </div>\
     </ui-component>";

/// A component with no slot at all.
const BADGE: &str = "<ui-component name=\"badge\">\
     <span class=\"badge\">tag</span>\
     </ui-component>";

#[test]
fn a_slot_stands_where_the_use_site_content_goes() {
    let compiled =
        compile(&document(CARD, "<ui-use component=\"card\"><span>hi</span></ui-use>")).expect("the document compiles");

    assert_eq!(
        tags(&compiled),
        ["html", "body", "div", "span"],
        "neither <slot> nor the content's place in it mounts"
    );
    assert_eq!(texts(&compiled), ["hi"]);
    let div = body_children(&compiled)[0];
    let span = compiled.element(div).unwrap().children[0];
    assert_eq!(compiled.element(span).unwrap().children.len(), 1);
}

#[test]
fn a_named_fill_reaches_the_slot_that_names_it() {
    let compiled = compile(&document(
        PANEL,
        "<ui-use component=\"panel\">\
         <p>body</p>\
         <ui-fill slot=\"head\"><h1>title</h1></ui-fill>\
         </ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(
        tags(&compiled),
        ["html", "body", "div", "header", "h1", "section", "p"],
        "the component's body decides the order, not the use site"
    );
    assert_eq!(texts(&compiled), ["title", "body"]);
}

#[test]
fn a_slot_no_one_filled_compiles_what_it_holds() {
    let definition = "<ui-component name=\"card\">\
         <ui-param name=\"tone\" default=\"calm\"></ui-param>\
         <div><slot><span>$tone</span></slot></div>\
         </ui-component>";
    let compiled = compile(&document(
        definition,
        "<ui-use component=\"card\"></ui-use>\
         <ui-use component=\"card\"><em>filled</em></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(tags(&compiled), ["html", "body", "div", "span", "div", "em"]);
    assert_eq!(
        texts(&compiled),
        ["calm", "filled"],
        "the fallback is the component's own body and reads its parameters"
    );
}

#[test]
fn each_use_site_projects_its_own_content() {
    let compiled = compile(&document(
        CARD,
        "<ui-use component=\"card\"><span>one</span></ui-use>\
         <ui-use component=\"card\"><em>two</em></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(texts(&compiled), ["one", "two"]);
    let [first, second] = body_children(&compiled)[..] else {
        panic!("two instances stand under the body");
    };
    let one = compiled.element(first).unwrap().children[0];
    let two = compiled.element(second).unwrap().children[0];
    assert_ne!(
        compiled.instance_path(one),
        compiled.instance_path(two),
        "projected content is told apart by the instance holding it"
    );
}

#[test]
fn projected_content_keeps_its_identity_and_provenance() {
    let markup = "<html>\n<body>\n<ui-component name=\"card\">\n<div class=\"card\"><slot></slot></div>\n</ui-component>\n<ui-use component=\"card\">\n<span data-acacia-id=\"tag\">hi</span>\n</ui-use>\n</body>\n</html>\n";
    let compiled = compile(markup).expect("the document compiles");

    let div = body_children(&compiled)[0];
    assert_eq!(compiled.source().line(div), Some(4));
    let [holder] = compiled.instance_path(div)[..] else {
        panic!("the card body stands in one instance");
    };
    let span = compiled
        .element_by_local_id_in(Some(holder), "tag")
        .expect("the authored identity survives projection");
    assert_eq!(
        compiled.source().line(span),
        Some(7),
        "provenance is the line the use site wrote it on"
    );
    assert_eq!(
        compiled.instance_path(span),
        [holder],
        "projected content takes the path of the component holding it"
    );
    let instance = compiled.instance(holder).expect("the instance resolves");
    assert_eq!(compiled.string(instance.component), "card");
    assert_eq!(instance.source.line, 6, "the instance remembers the use site");
}

#[test]
fn projected_content_reads_the_scope_it_was_written_in() {
    let outer = "<ui-component name=\"outer\">\
         <ui-param name=\"title\"></ui-param>\
         <ui-use component=\"card\"><span>$title</span></ui-use>\
         </ui-component>";
    let compiled = compile(&document(
        &format!("{CARD}{outer}"),
        "<ui-use component=\"outer\" title=\"deep\"></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(
        texts(&compiled),
        ["deep"],
        "the projected span reads the component that wrote it"
    );
    let div = body_children(&compiled)[0];
    let span = compiled.element(div).unwrap().children[0];
    let path = compiled.instance_path(span);
    assert_eq!(path.len(), 2);
    assert_eq!(compiled.string(compiled.instance(path[0]).unwrap().component), "outer");
    assert_eq!(compiled.string(compiled.instance(path[1]).unwrap().component), "card");
}

#[test]
fn projected_content_cannot_read_the_parameters_of_the_component_holding_it() {
    let definition = "<ui-component name=\"card\">\
         <ui-param name=\"tone\" default=\"calm\"></ui-param>\
         <div class=\"$tone\"><slot></slot></div>\
         </ui-component>";
    let outer = "<ui-component name=\"outer\">\
         <ui-use component=\"card\"><span>$tone</span></ui-use>\
         </ui-component>";
    let errors = compile(&document(
        &format!("{definition}{outer}"),
        "<ui-use component=\"outer\"></ui-use>",
    ))
    .expect_err("tone is the card's parameter, not the outer component's");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownComponentParam {
            name: "tone".to_owned()
        }]
    );
}

#[test]
fn a_dollar_projected_from_document_scope_stays_the_text_the_author_wrote() {
    let compiled = compile(&document(
        CARD,
        "<ui-use component=\"card\"><span>$total due</span></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(
        texts(&compiled),
        ["$total due"],
        "content written outside any component body reads no parameters"
    );
}

#[test]
fn a_component_forwards_its_own_slot_into_another() {
    let frame = "<ui-component name=\"frame\">\
         <section><slot></slot></section>\
         </ui-component>";
    let card = "<ui-component name=\"card\">\
         <ui-use component=\"frame\">\
         <ui-fill><div class=\"card\"><slot name=\"body\"></slot></div></ui-fill>\
         </ui-use>\
         </ui-component>";
    let compiled = compile(&document(
        &format!("{frame}{card}"),
        "<ui-use component=\"card\"><ui-fill slot=\"body\"><span>hi</span></ui-fill></ui-use>",
    ))
    .expect("the document compiles");

    assert_eq!(tags(&compiled), ["html", "body", "section", "div", "span"]);
    assert_eq!(texts(&compiled), ["hi"]);
    let section = body_children(&compiled)[0];
    let div = compiled.element(section).unwrap().children[0];
    let span = compiled.element(div).unwrap().children[0];
    let path = compiled.instance_path(span);
    let names: Vec<&str> = path
        .iter()
        .map(|instance| compiled.string(compiled.instance(*instance).unwrap().component))
        .collect();
    assert_eq!(
        names,
        ["card", "frame"],
        "the innermost component holding the content owns its path"
    );
}

#[test]
fn content_a_component_declares_nowhere_to_hold_is_rejected() {
    let errors = compile(&document(BADGE, "<ui-use component=\"badge\"><div></div></ui-use>"))
        .expect_err("the instance has nowhere to put content");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownSlot {
            component: "badge".to_owned(),
            name: None,
        }]
    );
}

#[test]
fn a_fill_naming_a_slot_the_component_does_not_declare_is_rejected() {
    let errors = compile(&document(
        CARD,
        "<ui-use component=\"card\"><ui-fill slot=\"foot\"><div></div></ui-fill></ui-use>",
    ))
    .expect_err("card declares no foot slot");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownSlot {
            component: "card".to_owned(),
            name: Some("foot".to_owned()),
        }]
    );
}

#[test]
fn one_slot_is_filled_once() {
    let errors = compile(&document(
        PANEL,
        "<ui-use component=\"panel\">\
         <ui-fill slot=\"head\"><h1>one</h1></ui-fill>\
         <ui-fill slot=\"head\"><h1>two</h1></ui-fill>\
         </ui-use>",
    ))
    .expect_err("the head slot holds one thing");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::DuplicateFill {
            name: Some("head".to_owned())
        }]
    );
}

#[test]
fn a_component_declares_each_slot_once() {
    let definition = "<ui-component name=\"card\">\
         <div><slot name=\"body\"></slot><slot name=\"body\"></slot></div>\
         </ui-component>";
    let errors = compile(&document(definition, "<div></div>")).expect_err("one name holds one place");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::DuplicateSlot {
            component: "card".to_owned(),
            name: Some("body".to_owned()),
        }]
    );
}

#[test]
fn a_slot_and_a_fill_are_rejected_where_nothing_reads_them() {
    let errors = compile(&document(
        CARD,
        "<slot></slot><ui-fill slot=\"head\"><div></div></ui-fill>",
    ))
    .expect_err("neither stands where it can be read");

    assert_eq!(
        kinds(&errors),
        [
            UiCompileErrorKind::SlotOutsideComponent,
            UiCompileErrorKind::FillOutsideInstance,
        ]
    );
}

#[test]
fn a_slot_name_that_is_no_identity_is_reported_once() {
    let definition = "<ui-component name=\"card\">\
         <div><slot name=\"9lives\"></slot></div>\
         </ui-component>";
    let errors = compile(&document(
        definition,
        "<ui-use component=\"card\"></ui-use><ui-use component=\"card\"></ui-use>",
    ))
    .expect_err("9lives is no identity");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::InvalidComponentName {
            attribute: "name".to_owned(),
            value: "9lives".to_owned(),
        }],
        "a definition is read once, however often it is used"
    );
}

#[test]
fn a_slot_problem_names_the_slot_and_answers_it_as_the_rejected_value() {
    let filled_twice = compile(&document(
        PANEL,
        "<ui-use component=\"panel\">\
         <ui-fill slot=\"head\"><h1>one</h1></ui-fill>\
         <ui-fill slot=\"head\"><h1>two</h1></ui-fill>\
         </ui-use>",
    ))
    .expect_err("the head slot holds one thing");
    let [error] = filled_twice.errors() else {
        panic!("one slot is filled twice, got {filled_twice}");
    };
    assert_eq!(error.kind.to_string(), "the slot 'head' is filled twice");
    assert_eq!(
        error.kind.rejected_value(),
        Some("head"),
        "a reader offering a rename is handed the slot name itself"
    );

    let unknown = compile(&document(
        CARD,
        "<ui-use component=\"card\"><ui-fill slot=\"foot\"><div></div></ui-fill></ui-use>",
    ))
    .expect_err("card declares no foot slot");
    let [error] = unknown.errors() else {
        panic!("one fill names an undeclared slot, got {unknown}");
    };
    assert_eq!(error.kind.rejected_value(), Some("foot"));

    let definition = "<ui-component name=\"card\">\
         <div><slot></slot><slot></slot></div>\
         </ui-component>";
    let declared_twice =
        compile(&document(definition, "<div></div>")).expect_err("one component holds one default slot");
    let [error] = declared_twice.errors() else {
        panic!("one default slot is declared twice, got {declared_twice}");
    };
    assert_eq!(
        error.kind.to_string(),
        "the default slot is declared twice by the component 'card'"
    );
    assert_eq!(
        error.kind.rejected_value(),
        None,
        "the default slot has no name an author wrote"
    );
}
