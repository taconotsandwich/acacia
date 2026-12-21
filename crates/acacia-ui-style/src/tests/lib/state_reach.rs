// -----------------------------------------------------------------------
// How far an element's interaction state carries into the cascade
// -----------------------------------------------------------------------

/// `body > .panel > (.row > span, #after)`, with the row in `row_state`.
fn reach_dom(row_state: PseudoState) -> (TestDom, [u32; 5]) {
    let mut dom = TestDom::multi();
    let body = dom.add_node("body", None, &[], None);
    let panel = dom.add_node("div", None, &["panel"], Some(body));
    let row = dom.add_node("div", None, &["row"], Some(panel));
    let label = dom.add_node("span", None, &[], Some(row));
    let after = dom.add_node("div", Some("after"), &[], Some(panel));
    dom.set_pseudo(row, row_state);
    (dom.build(), [body, panel, row, label, after])
}

/// How far flipping `changed` on `node` carries under `css`.
fn reach(css: &str, dom: &TestDom, node: u32, changed: PseudoState) -> StateReach {
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    state_flip_reach(dom, &[sheet], ent(node), changed)
}

#[test]
fn a_state_no_rule_reads_on_an_element_reaches_nothing() {
    let (dom, [body, panel, row, label, _]) = reach_dom(PseudoState::empty());
    let css = ".row:hover { color: red; } button:active { color: blue; }";
    for node in [body, panel, label] {
        assert_eq!(
            reach(css, &dom, node, PseudoState::HOVER),
            StateReach::Nowhere,
            "node {node} is no row"
        );
    }
    assert_eq!(
        reach(css, &dom, row, PseudoState::ACTIVE),
        StateReach::Nowhere,
        "no rule reads a row pressed"
    );
    assert_eq!(reach(css, &dom, row, PseudoState::HOVER), StateReach::Itself);
    assert_eq!(
        reach(css, &dom, row, PseudoState::HOVER | PseudoState::FOCUS_WITHIN),
        StateReach::Itself,
        "one flipped state a rule reads is enough"
    );
}

#[test]
fn a_state_that_did_not_flip_still_has_to_hold() {
    let css = ".row:hover:focus { color: red; }";
    let (dom, [_, _, row, _, _]) = reach_dom(PseudoState::empty());
    assert_eq!(
        reach(css, &dom, row, PseudoState::HOVER),
        StateReach::Nowhere,
        "the row is not focused, so its hover cannot match"
    );
    let (dom, [_, _, row, _, _]) = reach_dom(PseudoState::FOCUS);
    assert_eq!(reach(css, &dom, row, PseudoState::HOVER), StateReach::Itself);
}

#[test]
fn a_combinator_carries_a_state_into_the_element_or_past_it() {
    let (dom, [_, panel, row, _, _]) = reach_dom(PseudoState::empty());
    let hover = PseudoState::HOVER;
    assert_eq!(
        reach(".panel:hover span { color: red; }", &dom, panel, hover),
        StateReach::Within
    );
    assert_eq!(
        reach(".panel:hover .row + #after { color: red; }", &dom, panel, hover),
        StateReach::Within,
        "a sibling step inside the panel stays inside it"
    );
    assert_eq!(
        reach(".row:hover + #after { color: red; }", &dom, row, hover),
        StateReach::Beside
    );
    assert_eq!(
        reach(".row:hover ~ div span { color: red; }", &dom, row, hover),
        StateReach::Beside
    );
}

#[test]
fn a_negation_reads_a_state_where_it_is_asked() {
    let (dom, [_, panel, row, _, _]) = reach_dom(PseudoState::empty());
    let hover = PseudoState::HOVER;
    let css = ".row:not(:hover) { color: red; }";
    assert_eq!(reach(css, &dom, row, hover), StateReach::Itself);
    assert_eq!(
        reach(css, &dom, panel, hover),
        StateReach::Nowhere,
        "the negation is asked of a row, and the panel is none"
    );
    assert_eq!(
        reach(".row:not(.panel:hover *) { color: red; }", &dom, panel, hover),
        StateReach::Within,
        "asked of the row, about the panel it sits in"
    );
}

#[test]
fn a_functional_selector_that_reads_no_flipped_state_still_has_to_hold() {
    let (dom, [_, _, row, _, _]) = reach_dom(PseudoState::empty());
    let hover = PseudoState::HOVER;
    assert_eq!(
        reach("div:hover:not(#after) { color: red; }", &dom, row, hover),
        StateReach::Itself,
        "the row is not #after, so its hover can match"
    );
    assert_eq!(
        reach("div:hover:not(.row) { color: red; }", &dom, row, hover),
        StateReach::Nowhere,
        "the row is a row, so its hover cannot match"
    );
    assert_eq!(
        reach("div:hover:is(.panel) { color: red; }", &dom, row, hover),
        StateReach::Nowhere,
        "the row is no panel"
    );
}

#[test]
fn the_user_agent_sheet_reads_no_interaction_state() {
    let (dom, [body, panel, row, label, after]) = reach_dom(PseudoState::empty());
    for node in [body, panel, row, label, after] {
        assert_eq!(
            state_flip_reach(&dom, &[], ent(node), PseudoState::all()),
            StateReach::Nowhere
        );
    }
}

#[test]
fn functional_selectors_propagate_interaction_reach() {
    let (dom, [_body, panel, row, _label, _after]) = reach_dom(PseudoState::empty());
    let hover = PseudoState::HOVER;
    assert_eq!(reach(":is(.row:hover, #other) { color: red; }", &dom, row, hover), StateReach::Itself);
    assert_eq!(
        reach(":where(.panel:hover > .row) { color: red; }", &dom, panel, hover),
        StateReach::Within
    );
    assert_eq!(
        reach("div:nth-child(1 of .row:hover) { color: red; }", &dom, row, hover),
        StateReach::Beside
    );
}
