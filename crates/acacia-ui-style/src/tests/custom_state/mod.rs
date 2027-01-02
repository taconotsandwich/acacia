//! One store, one identity per name, and a selector that asks about it.
//!
//! These tests pin the two halves of a custom state meeting at one number: a
//! name interned twice is one identifier, an author's `:state(name)` carries
//! that identifier, and matching asks the tree for it instead of comparing
//! strings.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ui_api::UIStateId;

use crate::custom_state::{custom_state_id, custom_state_name, intern_custom_state};
use crate::parser::{CssDropReason, parse_stylesheet, parse_stylesheet_with_diagnostics};
use crate::pseudo::PseudoState;
use crate::selector::{DomAccess, match_selector_text};

/// One element that carries classes and custom states, which is all a
/// `:state()` selector reads.
struct StateDom {
    tag: String,
    classes: Vec<String>,
    states: Vec<UIStateId>,
}

impl StateDom {
    fn new(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            classes: Vec::new(),
            states: Vec::new(),
        }
    }

    fn with_class(mut self, class: &str) -> Self {
        self.classes.push(class.to_owned());
        self
    }

    fn with_state(mut self, name: &str) -> Self {
        self.states.push(intern_custom_state(name));
        self
    }
}

impl DomAccess for StateDom {
    fn tag(&self, _idx: Entity) -> &str {
        &self.tag
    }
    fn id(&self, _idx: Entity) -> Option<&str> {
        None
    }
    fn classes(&self, _idx: Entity) -> &[String] {
        &self.classes
    }
    fn pseudo_state(&self, _idx: Entity) -> PseudoState {
        PseudoState::empty()
    }
    fn parent_idx(&self, _idx: Entity) -> Option<Entity> {
        None
    }
    fn child_count(&self, _idx: Entity) -> usize {
        0
    }
    fn child_at(&self, _idx: Entity, _position: usize) -> Option<Entity> {
        None
    }
    fn has_custom_state(&self, _idx: Entity, state: UIStateId) -> bool {
        self.states.contains(&state)
    }
}

/// Whether one selector matches the element, refusing a selector the engine
/// does not implement.
fn matches(dom: &StateDom, selector: &str) -> bool {
    match_selector_text(dom, Entity::new(0, 1), selector)
        .expect("test selector must be one the engine implements")
        .is_some()
}

#[test]
fn one_name_has_one_identifier_however_often_it_is_interned() {
    let first = intern_custom_state("expanded");
    let again = intern_custom_state("expanded");
    let other = intern_custom_state("collapsed");

    assert_eq!(first, again, "a name is interned once");
    assert_ne!(first, other, "two names are two states");
    assert!(!first.is_none(), "the empty identity names no state");
    assert_eq!(custom_state_id("expanded"), Some(first));
    assert_eq!(custom_state_name(first).as_deref(), Some("expanded"));
}

#[test]
fn a_name_nothing_has_used_has_no_identifier_and_reading_one_does_not_make_it() {
    assert_eq!(custom_state_id("never-written-by-anything"), None);
    assert_eq!(
        custom_state_id("never-written-by-anything"),
        None,
        "asking twice still does not intern it"
    );
    assert_eq!(custom_state_name(UIStateId::NONE), None);
    assert_eq!(
        custom_state_name(UIStateId::new(u32::MAX)),
        None,
        "a number no interning produced names nothing"
    );
}

#[test]
fn a_state_selector_matches_the_element_that_carries_the_state() {
    let opened = StateDom::new("div").with_state("open");
    let closed = StateDom::new("div");

    assert!(matches(&opened, "div:state(open)"));
    assert!(
        !matches(&closed, "div:state(open)"),
        "an element without the state is not matched"
    );
    assert!(
        !matches(&opened, "div:state(shut)"),
        "a state is matched by identity, not by carrying any state at all"
    );
}

#[test]
fn a_state_selector_is_written_back_as_the_name_the_author_wrote() {
    let sheet = parse_stylesheet(".panel:state(open) { opacity: 0.5; }").expect("test css must parse");
    let rule = sheet.rules.first().expect("the rule is not dropped");
    let canonical = rule.selectors.clone();
    let selector = canonical.first().expect("the rule carries one selector");

    assert_eq!(selector.to_string(), ".panel:state(open)");

    // The canonical text is what a compiled document stores, so it has to
    // parse back into the same match.
    let dom = StateDom::new("div").with_class("panel").with_state("open");
    assert!(matches(&dom, &selector.to_string()));
}

#[test]
fn a_state_weighs_the_same_as_a_class() {
    let dom = StateDom::new("div").with_class("open").with_state("open");

    let by_state = match_selector_text(&dom, Entity::new(0, 1), "div:state(open)")
        .expect("supported selector")
        .expect("the element carries the state");
    let by_class = match_selector_text(&dom, Entity::new(0, 1), "div.open")
        .expect("supported selector")
        .expect("the element carries the class");

    assert_eq!(by_state.specificity, by_class.specificity);
}

#[test]
fn a_state_selector_that_names_no_identifier_is_refused() {
    let dom = StateDom::new("div").with_state("open");

    assert!(match_selector_text(&dom, Entity::new(0, 1), ":state()").is_err());
    assert!(match_selector_text(&dom, Entity::new(0, 1), ":state(\"open\")").is_err());
    assert!(match_selector_text(&dom, Entity::new(0, 1), ":state(2)").is_err());
    assert!(
        match_selector_text(&dom, Entity::new(0, 1), ":unknown(open)").is_err(),
        "`state` is the only functional pseudo-class the engine has"
    );
}

#[test]
fn a_rule_with_a_malformed_state_selector_is_dropped_with_a_diagnostic() {
    let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(".panel:state(1) { opacity: 0.5; }");

    assert!(sheet.rules.is_empty(), "the rule never applies");
    let refusals = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.reason == CssDropReason::UnsupportedSelector)
        .count();
    assert_eq!(refusals, 1, "the author is told which selector was dropped");
}

#[test]
fn a_rule_reports_every_state_its_selectors_ask_about() {
    let sheet = parse_stylesheet(
        ".panel:state(open) .row:state(busy), .panel:state(open):not(:state(closing)) { opacity: 0.5; }",
    )
    .expect("the selectors are ones the engine parses");
    let rule = sheet.rules.first().expect("the sheet holds one rule");

    let mut names = rule
        .custom_states()
        .into_iter()
        .map(|state| custom_state_name(state).expect("a parsed state was interned"))
        .collect::<Vec<_>>();
    names.sort();

    assert_eq!(
        names,
        ["busy", "closing", "open"],
        "every state the rule reads is reported once, including one inside `:not()`"
    );
}

#[test]
fn a_rule_that_asks_about_no_state_reports_none() {
    let sheet = parse_stylesheet(".panel:hover::before { content: \"x\"; }").expect("supported selector");
    let rule = sheet.rules.first().expect("the sheet holds one rule");

    assert!(
        rule.custom_states().is_empty(),
        "an interaction pseudo-class is not a custom state"
    );
}
