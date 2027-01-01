// -----------------------------------------------------------------------
// The states a running interface is in, and the fragment of an element that
// a selection gives a style of its own
// -----------------------------------------------------------------------

/// A tree that answers only what the presentation states ask: the state the
/// runtime put on a node, and what a control's own machinery says about it.
struct PresentationDom {
    nodes: Vec<PresentationNode>,
}

struct PresentationNode {
    tag: String,
    pseudo_state: PseudoState,
    checked: bool,
    indeterminate: bool,
    placeholder_shown: bool,
    open: bool,
    parent: Option<u32>,
    children: Vec<u32>,
}

impl PresentationNode {
    fn new(tag: &str, parent: Option<u32>) -> Self {
        Self {
            tag: tag.to_owned(),
            pseudo_state: PseudoState::empty(),
            checked: false,
            indeterminate: false,
            placeholder_shown: false,
            open: false,
            parent,
            children: Vec::new(),
        }
    }
}

impl PresentationDom {
    /// One element with nothing around it.
    fn one(tag: &str) -> Self {
        Self {
            nodes: vec![PresentationNode::new(tag, None)],
        }
    }

    /// An element holding one child, which is where a question about what is
    /// inside an element has an answer worth reading.
    fn holding(tag: &str, child: &str) -> Self {
        let mut dom = Self::one(tag);
        dom.nodes.push(PresentationNode::new(child, Some(0)));
        dom.nodes[0].children.push(1);
        dom
    }

    fn with_state(mut self, idx: u32, state: PseudoState) -> Self {
        self.nodes[idx as usize].pseudo_state = state;
        self
    }

    fn with_checked(mut self, idx: u32) -> Self {
        self.nodes[idx as usize].checked = true;
        self
    }

    fn with_indeterminate(mut self, idx: u32) -> Self {
        self.nodes[idx as usize].indeterminate = true;
        self
    }

    fn with_placeholder_shown(mut self, idx: u32) -> Self {
        self.nodes[idx as usize].placeholder_shown = true;
        self
    }

    fn with_open(mut self, idx: u32) -> Self {
        self.nodes[idx as usize].open = true;
        self
    }
}

impl DomAccess for PresentationDom {
    fn tag(&self, idx: Entity) -> &str {
        &self.nodes[idx.index() as usize].tag
    }
    fn id(&self, _idx: Entity) -> Option<&str> {
        None
    }
    fn classes(&self, _idx: Entity) -> &[String] {
        &[]
    }
    fn pseudo_state(&self, idx: Entity) -> PseudoState {
        self.nodes[idx.index() as usize].pseudo_state
    }
    fn parent_idx(&self, idx: Entity) -> Option<Entity> {
        self.nodes[idx.index() as usize].parent.map(ent)
    }
    fn child_count(&self, idx: Entity) -> usize {
        self.nodes[idx.index() as usize].children.len()
    }
    fn child_at(&self, idx: Entity, position: usize) -> Option<Entity> {
        self.nodes[idx.index() as usize]
            .children
            .get(position)
            .copied()
            .map(ent)
    }
    fn is_checked(&self, idx: Entity) -> bool {
        self.nodes[idx.index() as usize].checked
    }
    fn is_indeterminate(&self, idx: Entity) -> bool {
        self.nodes[idx.index() as usize].indeterminate
    }
    fn is_placeholder_shown(&self, idx: Entity) -> bool {
        self.nodes[idx.index() as usize].placeholder_shown
    }
    fn is_open(&self, idx: Entity) -> bool {
        self.nodes[idx.index() as usize].open
    }
}

/// Whether one selector matches one node, refusing a selector the engine does
/// not implement.
fn state_matches(dom: &PresentationDom, idx: u32, selector: &str) -> bool {
    match_selector_text(dom, ent(idx), selector)
        .expect("test selector must be one the engine implements")
        .is_some()
}

/// The style of one fragment of one element, under no viewport and no media
/// condition.
fn resolve_fragment(
    dom: &PresentationDom,
    idx: u32,
    slot: PseudoElement,
    element_style: &ComputedStyle,
    stylesheets: &[Stylesheet],
) -> Option<ComputedStyle> {
    StyleResolver::resolve_pseudo_element(
        dom,
        ent(idx),
        slot,
        PseudoState::empty(),
        element_style,
        stylesheets,
        StyleContext::on(MediaEnvironment::default()),
    )
}

#[test]
fn focus_visible_is_focus_the_element_advertises_and_not_every_focus() {
    let advertised = PresentationDom::one("input")
        .with_state(0, PseudoState::FOCUS | PseudoState::FOCUS_VISIBLE);
    let quiet = PresentationDom::one("input").with_state(0, PseudoState::FOCUS);

    assert!(state_matches(&advertised, 0, "input:focus"));
    assert!(state_matches(&advertised, 0, "input:focus-visible"));
    assert!(state_matches(&quiet, 0, "input:focus"));
    assert!(
        !state_matches(&quiet, 0, "input:focus-visible"),
        "focus the element does not advertise is still focus"
    );
}

#[test]
fn focus_within_answers_for_the_element_the_focus_is_inside() {
    let dom = PresentationDom::holding("form", "input")
        .with_state(0, PseudoState::FOCUS_WITHIN)
        .with_state(1, PseudoState::FOCUS | PseudoState::FOCUS_WITHIN);

    assert!(state_matches(&dom, 0, "form:focus-within"));
    assert!(
        !state_matches(&dom, 0, "form:focus"),
        "an element the focus is inside does not itself have the focus"
    );
    assert!(
        state_matches(&dom, 1, "input:focus-within"),
        "the focused element is inside itself"
    );
}

#[test]
fn the_control_states_are_read_from_the_tree_rather_than_from_a_flag() {
    let mixed = PresentationDom::one("input").with_indeterminate(0);
    let chosen = PresentationDom::one("option").with_checked(0);
    let empty = PresentationDom::one("input").with_placeholder_shown(0);
    let plain = PresentationDom::one("input");

    assert!(state_matches(&mixed, 0, ":indeterminate"));
    assert!(state_matches(&chosen, 0, ":checked"));
    assert!(state_matches(&empty, 0, ":placeholder-shown"));
    assert!(match_selector_text(&chosen, ent(0), ":selected").is_err());
    for selector in [":indeterminate", ":checked", ":placeholder-shown"] {
        assert!(
            !state_matches(&plain, 0, selector),
            "a control in none of these states matches {selector}"
        );
    }
}

#[test]
fn the_engine_names_its_fragments_and_no_others() {
    let dom = PresentationDom::one("p");

    for pseudo in PseudoElement::ALL {
        let selector = format!("p{}", pseudo.css_name());
        assert_eq!(
            match_selector_text(&dom, ent(0), &selector),
            Ok(None),
            "{selector} parses, and asks nothing about the element"
        );
    }
    for selector in ["p::first-line", "p::spelling-error", "p::unknown"] {
        assert!(
            match_selector_text(&dom, ent(0), selector).is_err(),
            "{selector} names a fragment the engine does not have"
        );
    }
}

#[test]
fn a_rule_written_for_a_fragment_says_nothing_about_the_element() {
    let sheet = parse_stylesheet("p { color: black; } p::selection { color: white; }")
        .expect("test css must parse");
    let dom = PresentationDom::one("p");

    let style = resolve_style(&dom, 0, None, &[sheet]);

    assert!(
        style.color.r() < 0.01,
        "the element keeps its own colour, got {:?}",
        style.color
    );
}

#[test]
fn a_selection_rule_gives_the_fragment_a_style_the_element_does_not_have() {
    let sheet = parse_stylesheet(
        "p { color: black; font-size: 20px; } \
         p::selection { background-color: blue; color: white; }",
    )
    .expect("test css must parse");
    let sheets = [sheet];
    let dom = PresentationDom::one("p");
    let element = resolve_style(&dom, 0, None, &sheets);

    assert!(any_rule_targets(&sheets, PseudoElement::Selection));
    let fragment = resolve_fragment(&dom, 0, PseudoElement::Selection, &element, &sheets)
        .expect("the rule gives the fragment a style");

    assert!(fragment.color.r() > 0.99, "got {:?}", fragment.color);
    assert!(
        fragment.background_color.b() > 0.99,
        "got {:?}",
        fragment.background_color
    );
    assert_eq!(
        fragment.font_size, element.font_size,
        "a fragment inherits from the element it hangs off"
    );
}

#[test]
fn a_fragment_no_rule_names_has_no_style_at_all() {
    let sheet = parse_stylesheet("p { color: black; } div::selection { color: white; }")
        .expect("test css must parse");
    let sheets = [sheet];
    let dom = PresentationDom::one("p");
    let element = resolve_style(&dom, 0, None, &sheets);

    assert!(
        any_rule_targets(&sheets, PseudoElement::Selection),
        "the document has such a rule even though this element is not matched"
    );
    assert!(
        resolve_fragment(&dom, 0, PseudoElement::Selection, &element, &sheets).is_none(),
        "a fragment nobody wrote a rule for has no style rather than an initial one"
    );
}

#[test]
fn a_document_with_no_selection_rule_is_known_to_have_none() {
    let sheet = parse_stylesheet("p { color: black; }").expect("test css must parse");

    assert!(!any_rule_targets(&[sheet], PseudoElement::Selection));
}

#[test]
fn fragment_rules_cascade_by_specificity_like_any_other() {
    let sheet = parse_stylesheet("p::selection { color: white; } ::selection { color: black; }")
        .expect("test css must parse");
    let sheets = [sheet];
    let dom = PresentationDom::one("p");
    let element = resolve_style(&dom, 0, None, &sheets);

    let fragment = resolve_fragment(&dom, 0, PseudoElement::Selection, &element, &sheets)
        .expect("both rules reach the fragment");

    assert!(
        fragment.color.r() > 0.99,
        "the more specific rule wins over the later one, got {:?}",
        fragment.color
    );
}

#[test]
fn pseudo_element_state_matching_uses_part_state_apart_from_owner() {
    let sheet = parse_stylesheet(
        "dialog { color: black; } \
         dialog::backdrop { opacity: 0.25; } \
         dialog::backdrop:hover { opacity: 0.5; } \
         dialog::backdrop:hover:active { opacity: 0.75; }",
    )
    .expect("test css must parse");
    let sheets = [sheet];
    // Hovering the owner alone must not activate `::backdrop:hover`.
    let dom = PresentationDom::one("dialog").with_state(0, PseudoState::HOVER | PseudoState::ACTIVE);
    let element = resolve_style(&dom, 0, None, &sheets);

    let resting = StyleResolver::resolve_pseudo_element(
        &dom,
        ent(0),
        PseudoElement::Backdrop,
        PseudoState::empty(),
        &element,
        &sheets,
        StyleContext::on(MediaEnvironment::default()),
    )
    .expect("resting backdrop resolves");
    assert_eq!(resting.opacity, 0.25);

    let hovered = StyleResolver::resolve_pseudo_element(
        &dom,
        ent(0),
        PseudoElement::Backdrop,
        PseudoState::HOVER,
        &element,
        &sheets,
        StyleContext::on(MediaEnvironment::default()),
    )
    .expect("hovered backdrop resolves");
    assert_eq!(hovered.opacity, 0.5);

    let active = StyleResolver::resolve_pseudo_element(
        &dom,
        ent(0),
        PseudoElement::Backdrop,
        PseudoState::HOVER | PseudoState::ACTIVE,
        &element,
        &sheets,
        StyleContext::on(MediaEnvironment::default()),
    )
    .expect("active hovered backdrop resolves");
    assert_eq!(active.opacity, 0.75);

    // Non-user-action pseudo-classes after a pseudo-element are rejected.
    let (bad, diags) = parse_stylesheet_with_diagnostics("dialog::backdrop:disabled { opacity: 0.1; }");
    assert!(bad.rules.is_empty());
    assert_eq!(diags.len(), 1);
}

/// Selectors 4 §3.6.3: the logical combinations of user action
/// pseudo-classes follow a pseudo-element and read the part's own state.
#[test]
fn logical_combinations_after_a_pseudo_element_read_the_part_state() {
    let sheet = parse_stylesheet(
        "dialog::backdrop:not(:hover) { opacity: 0.25; } \
         dialog::backdrop:is(:focus, :active) { opacity: 0.75; }",
    )
    .expect("test css must parse");
    let sheets = [sheet];
    let dom = PresentationDom::one("dialog");
    let element = resolve_style(&dom, 0, None, &sheets);
    let backdrop = |part_state| {
        StyleResolver::resolve_pseudo_element(
            &dom,
            ent(0),
            PseudoElement::Backdrop,
            part_state,
            &element,
            &sheets,
            StyleContext::on(MediaEnvironment::default()),
        )
        .map(|style| style.opacity)
    };
    assert_eq!(backdrop(PseudoState::empty()), Some(0.25));
    assert_eq!(backdrop(PseudoState::HOVER), None);
    assert_eq!(backdrop(PseudoState::ACTIVE), Some(0.75));
}

#[test]
fn ua_hides_a_dialog_that_is_not_open_unless_the_author_sets_its_display() {
    let closed = PresentationDom::one("dialog");
    let open = PresentationDom::one("dialog").with_open(0);
    let author = parse_stylesheet("dialog { display: flex; }").unwrap();
    assert_eq!(resolve_style(&closed, 0, None, &[]).display, Display::None);
    assert_eq!(resolve_style(&open, 0, None, &[]).display, Display::Block);
    assert_eq!(
        resolve_style(&closed, 0, None, std::slice::from_ref(&author)).display,
        Display::Flex,
        "an author rule beats the user-agent rule that hides a closed dialog"
    );
    assert_eq!(resolve_style(&open, 0, None, &[author]).display, Display::Flex);
}

#[test]
fn ua_dialog_rules_centre_unanchored_dialogs_and_fix_modal_dialogs() {
    let dom = PresentationDom::one("dialog");
    let non_modal = resolve_style(&dom, 0, None, &[]);
    assert_eq!(
        non_modal.display,
        Display::None,
        "a dialog that is not open is hidden by the user-agent sheet"
    );
    assert_eq!(non_modal.position, Position::Absolute);
    assert_eq!(non_modal.position_area, PositionArea::None);
    assert_eq!(non_modal.inset.left, LengthPercentageAuto::Px(0.0));
    assert_eq!(non_modal.inset.right, LengthPercentageAuto::Px(0.0));
    assert_eq!(non_modal.inset.top, LengthPercentageAuto::Auto);
    assert_eq!(non_modal.inset.bottom, LengthPercentageAuto::Auto);
    assert_eq!(non_modal.margin, Sides::all(LengthPercentageAuto::Auto));
    assert_eq!(non_modal.width, LengthPercentageAuto::FitContent);
    assert_eq!(non_modal.height, LengthPercentageAuto::FitContent);
    assert_eq!(non_modal.border_style, Sides::all(BorderStyle::Solid));
    assert_eq!(non_modal.border_width, Sides::all(LengthPercentage::Px(3.0)));
    assert_eq!(non_modal.padding, Sides::all(LengthPercentage::Px(16.0)));
    assert_eq!(non_modal.max_width, LengthPercentageAuto::None);
    assert_eq!(non_modal.max_height, LengthPercentageAuto::None);
    assert_eq!(non_modal.overflow_x, Overflow::Visible);
    assert_eq!(non_modal.overflow_y, Overflow::Visible);

    struct ModalDialogDom(PresentationDom);
    impl DomAccess for ModalDialogDom {
        fn tag(&self, idx: Entity) -> &str {
            self.0.tag(idx)
        }
        fn id(&self, idx: Entity) -> Option<&str> {
            self.0.id(idx)
        }
        fn classes(&self, idx: Entity) -> &[String] {
            self.0.classes(idx)
        }
        fn pseudo_state(&self, idx: Entity) -> PseudoState {
            self.0.pseudo_state(idx)
        }
        fn parent_idx(&self, idx: Entity) -> Option<Entity> {
            self.0.parent_idx(idx)
        }
        fn child_count(&self, idx: Entity) -> usize {
            self.0.child_count(idx)
        }
        fn child_at(&self, idx: Entity, position: usize) -> Option<Entity> {
            self.0.child_at(idx, position)
        }
        fn attribute(&self, idx: Entity, name: &str) -> Option<&str> {
            self.0.attribute(idx, name)
        }
        fn is_modal(&self, _idx: Entity) -> bool {
            true
        }
    }

    let modal_dom = ModalDialogDom(PresentationDom::one("dialog"));
    let custom_font = parse_stylesheet("dialog { font-size: 20px; }").unwrap();
    let modal = resolve_style(&modal_dom, 0, None, &[custom_font]);
    assert_eq!(modal.position, Position::Fixed);
    assert_eq!(modal.overflow_x, Overflow::Auto);
    assert_eq!(modal.overflow_y, Overflow::Auto);
    assert_eq!(modal.inset, Sides::all(LengthPercentageAuto::Px(0.0)));
    assert_eq!(modal.margin, Sides::all(LengthPercentageAuto::Auto));
    assert_eq!(modal.width, LengthPercentageAuto::FitContent);
    assert_eq!(modal.height, LengthPercentageAuto::FitContent);
    assert_eq!(modal.border_style, Sides::all(BorderStyle::Solid));
    assert_eq!(modal.border_width, Sides::all(LengthPercentage::Px(3.0)));
    assert_eq!(modal.padding, Sides::all(LengthPercentage::Px(20.0)));
    let LengthPercentageAuto::Calc(max_w) = modal.max_width else {
        panic!("expected calc() max-width on dialog:modal, got {:?}", modal.max_width);
    };
    let LengthPercentageAuto::Calc(max_h) = modal.max_height else {
        panic!("expected calc() max-height on dialog:modal, got {:?}", modal.max_height);
    };
    assert_eq!(max_w.evaluate(400.0), 400.0 - 6.0 - 40.0);
    assert_eq!(max_h.evaluate(200.0), 200.0 - 6.0 - 40.0);
}

#[test]
fn ua_details_summary_rules_target_first_direct_summary_and_list_style_shorthand() {
    let sheet = parse_stylesheet(
        "li { list-style: disclosure-open inside; } \
         p { list-style: none; }",
    )
    .expect("list-style shorthand parses");
    let li = PresentationDom::one("li");
    let li_style = resolve_style(&li, 0, None, std::slice::from_ref(&sheet));
    assert_eq!(li_style.list_style_type, ListStyleType::DisclosureOpen);
    assert_eq!(li_style.list_style_position, ListStylePosition::Inside);
    let p = PresentationDom::one("p");
    let p_style = resolve_style(&p, 0, None, &[sheet]);
    assert_eq!(p_style.list_style_type, ListStyleType::None);

    struct DetailsDom {
        base: PresentationDom,
        open: bool,
    }
    impl DomAccess for DetailsDom {
        fn tag(&self, idx: Entity) -> &str {
            self.base.tag(idx)
        }
        fn id(&self, idx: Entity) -> Option<&str> {
            self.base.id(idx)
        }
        fn classes(&self, idx: Entity) -> &[String] {
            self.base.classes(idx)
        }
        fn pseudo_state(&self, idx: Entity) -> PseudoState {
            self.base.pseudo_state(idx)
        }
        fn parent_idx(&self, idx: Entity) -> Option<Entity> {
            self.base.parent_idx(idx)
        }
        fn child_count(&self, idx: Entity) -> usize {
            self.base.child_count(idx)
        }
        fn child_at(&self, idx: Entity, position: usize) -> Option<Entity> {
            self.base.child_at(idx, position)
        }
        fn is_open(&self, idx: Entity) -> bool {
            idx == ent(0) && self.open
        }
    }

    let mut base = PresentationDom::one("details");
    base.nodes.push(PresentationNode::new("p", Some(0)));
    base.nodes.push(PresentationNode::new("summary", Some(0)));
    base.nodes.push(PresentationNode::new("summary", Some(0)));
    base.nodes[0].children = vec![1, 2, 3];

    let closed_dom = DetailsDom { base, open: false };
    let first_closed = resolve_style(&closed_dom, 2, None, &[]);
    let second_closed = resolve_style(&closed_dom, 3, None, &[]);
    assert_eq!(first_closed.display, Display::ListItem);
    assert_eq!(first_closed.list_style_type, ListStyleType::DisclosureClosed);
    assert_eq!(first_closed.list_style_position, ListStylePosition::Inside);
    assert_eq!(
        first_closed.padding.left,
        LengthPercentage::Px(0.859375 * first_closed.font_size),
        "Chrome 156 pushes a disclosure summary's text 10.3125px at 12px"
    );
    assert_eq!(second_closed.display, Display::Block);
    assert_eq!(second_closed.padding.left, LengthPercentage::Px(0.0));

    let open_dom = DetailsDom {
        base: closed_dom.base,
        open: true,
    };
    let first_open = resolve_style(&open_dom, 2, None, &[]);
    assert_eq!(first_open.display, Display::ListItem);
    assert_eq!(first_open.list_style_type, ListStyleType::DisclosureOpen);
}

#[test]
fn logical_inline_insets_flip_under_rtl_and_compete_with_physical_insets() {
    let sheet = parse_stylesheet(
        "div { direction: rtl; inset-inline-start: 10px; inset-inline-end: 20px; } \
         p { direction: rtl; inset-inline: 12px 24px; right: 30px; } \
         span { inset-inline-start: 8px; left: 16px; }",
    )
    .unwrap();
    let div_style = resolve_style(&PresentationDom::one("div"), 0, None, std::slice::from_ref(&sheet));
    assert_eq!(div_style.inset.right, LengthPercentageAuto::Px(10.0));
    assert_eq!(div_style.inset.left, LengthPercentageAuto::Px(20.0));

    let p_style = resolve_style(&PresentationDom::one("p"), 0, None, std::slice::from_ref(&sheet));
    assert_eq!(p_style.inset.right, LengthPercentageAuto::Px(30.0));
    assert_eq!(p_style.inset.left, LengthPercentageAuto::Px(24.0));

    let span_style = resolve_style(&PresentationDom::one("span"), 0, None, &[sheet]);
    assert_eq!(span_style.inset.left, LengthPercentageAuto::Px(16.0));
}
