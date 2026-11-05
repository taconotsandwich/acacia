//! What a document's stylesheets declare besides plain rules, as the engine's
//! own parser reports it.

use crate::ui_document::{
    UiStyleConditionKind, UiStyleSourceKind, UiStylesheetSource, ui_style_facts,
};

/// One embedded source, the way the inspector hands its sheets over.
fn sources<'a>(css: &[(&'a str, &'a str)]) -> Vec<UiStylesheetSource<'a>> {
    css.iter()
        .map(|(key, css)| UiStylesheetSource {
            kind: UiStyleSourceKind::EmbeddedStyle,
            key,
            css,
        })
        .collect()
}

#[test]
fn a_sheet_of_plain_rules_declares_nothing_beyond_them() {
    let facts = ui_style_facts(&sources(&[("style:0", ".panel { color: white; }")]));

    assert!(
        facts.is_empty(),
        "a rule under no condition, asking about no state, is not a fact of its own: {facts:?}"
    );
}

#[test]
fn every_condition_is_reported_once_with_the_rules_that_stand_under_it() {
    let facts = ui_style_facts(&sources(&[(
        "style:0",
        r#"
        @media (min-width: 600px) {
          .panel { width: 480px; }
          .row { gap: 8px; }
        }
        @container card (min-width: 300px) {
          .row { gap: 12px; }
        }
        "#,
    )]));

    assert_eq!(facts.conditions.len(), 2, "{:?}", facts.conditions);

    let surface = &facts.conditions[0];
    assert_eq!(surface.kind, UiStyleConditionKind::Surface);
    assert_eq!(surface.rules, 2, "both rules stand under the one condition");
    assert_eq!(surface.source_key, "style:0");
    assert!(
        surface.text.contains("min-width"),
        "the condition reads back the way the engine writes it: {}",
        surface.text
    );

    let container = &facts.conditions[1];
    assert_eq!(container.kind, UiStyleConditionKind::Container);
    assert_eq!(container.rules, 1);
    assert!(
        container.text.contains("card") && container.text.contains("min-width"),
        "a container condition names the container it asks about: {}",
        container.text
    );
}

#[test]
fn a_custom_state_is_named_once_however_many_sources_ask_about_it() {
    let facts = ui_style_facts(&sources(&[
        ("style:0", ".panel:state(open) { opacity: 1; }"),
        (
            "theme.css",
            ".row:state(busy) { opacity: 0.5; }\n.panel:state(open) .row { gap: 0; }",
        ),
    ]));

    assert_eq!(
        facts.states,
        vec!["busy".to_string(), "open".to_string()],
        "the states this document has, whichever sheet asks about them"
    );
}

#[test]
fn a_pseudo_element_is_reported_only_while_a_rule_styles_it() {
    let styled = ui_style_facts(&sources(&[(
        "style:0",
        ".panel::before { content: \"*\"; }\n.panel::selection { color: black; }",
    )]));

    assert_eq!(
        styled.pseudo_elements,
        vec!["::before", "::selection"],
        "the derived boxes and the selection style a rule actually writes"
    );

    let unstyled = ui_style_facts(&sources(&[("style:0", ".panel { color: white; }")]));
    assert!(unstyled.pseudo_elements.is_empty());
}

#[test]
fn every_keyframes_rule_is_reported_with_the_blocks_it_holds() {
    let facts = ui_style_facts(&sources(&[(
        "style:0",
        r#"
        @keyframes pulse {
          from { opacity: 0; }
          50% { opacity: 1; }
          to { opacity: 0; }
        }
        .panel { animation-name: pulse; }
        "#,
    )]));

    assert_eq!(facts.animations.len(), 1);
    assert_eq!(facts.animations[0].name, "pulse");
    assert_eq!(facts.animations[0].blocks, 3);
    assert_eq!(facts.animations[0].source_key, "style:0");
}
