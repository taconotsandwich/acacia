use super::*;
use crate::selector::DomAccess;
use crate::specified::Declaration;

/// Resolve one element of a document shown on an ordinary surface that is laid
/// out in no viewport: a test that writes no viewport-relative unit and no
/// media condition does not depend on either.
fn resolve_style(
    dom: &dyn DomAccess,
    node: u32,
    parent: Option<&ComputedStyle>,
    stylesheets: &[Stylesheet],
) -> ComputedStyle {
    StyleResolver::resolve(
        dom,
        node,
        parent,
        stylesheets,
        StyleContext::on(MediaEnvironment::default()),
    )
}

/// The same, with every value the cascade refused.
fn resolve_style_with_diagnostics(
    dom: &dyn DomAccess,
    node: u32,
    parent: Option<&ComputedStyle>,
    stylesheets: &[Stylesheet],
) -> (ComputedStyle, Vec<StyleDiagnostic>) {
    StyleResolver::resolve_with_diagnostics(
        dom,
        node,
        parent,
        stylesheets,
        StyleContext::on(MediaEnvironment::default()),
    )
}

struct TestDom {
    nodes: Vec<TestDomNode>,
}

struct TestDomNode {
    tag: String,
    id: Option<String>,
    classes: Vec<String>,
    attributes: Vec<(String, String)>,
    inline_style: Vec<Declaration>,
    presentation: Vec<Declaration>,
    pseudo_state: PseudoState,
    checked: bool,
    disabled: bool,
    open: bool,
    popover_open: bool,
    modal: bool,
    parent: Option<u32>,
    children: Vec<u32>,
}

impl TestDom {
    fn single(tag: &str) -> Self {
        Self {
            nodes: vec![TestDomNode {
                tag: tag.to_owned(),
                id: None,
                classes: Vec::new(),
                attributes: Vec::new(),
                inline_style: Vec::new(),
                presentation: Vec::new(),
                pseudo_state: PseudoState::empty(),
                checked: false,
                disabled: false,
                open: false,
                popover_open: false,
                modal: false,
                parent: None,
                children: Vec::new(),
            }],
        }
    }

    fn with_id(mut self, id: &str) -> Self {
        self.nodes[0].id = Some(id.to_owned());
        self
    }

    fn with_class(mut self, class: &str) -> Self {
        self.nodes[0].classes.push(class.to_owned());
        self
    }

    fn with_attribute(mut self, name: &str, value: &str) -> Self {
        self.nodes[0]
            .attributes
            .push((name.to_owned(), value.to_owned()));
        self
    }

    fn with_inline_style(mut self, style: &str) -> Self {
        self.nodes[0].inline_style = crate::parser::parse_inline_style(style);
        self
    }

    /// Write one longhand the way a runtime style override does.
    fn with_presentation_property(mut self, property: &str, value: &str) -> Self {
        let written = crate::specified::presentation_declarations(property, value)
            .expect("test override must be one the grammar accepts");
        self.nodes[0].presentation.extend(written);
        self
    }

    fn with_checked(mut self, checked: bool) -> Self {
        self.nodes[0].checked = checked;
        self
    }

    fn with_disabled(mut self, disabled: bool) -> Self {
        self.nodes[0].disabled = disabled;
        self
    }

    fn with_open(mut self, open: bool) -> Self {
        self.nodes[0].open = open;
        self
    }

    fn with_popover_open(mut self, popover_open: bool) -> Self {
        self.nodes[0].popover_open = popover_open;
        self
    }

    fn with_modal(mut self, modal: bool) -> Self {
        self.nodes[0].modal = modal;
        self
    }
}

impl DomAccess for TestDom {
    fn tag(&self, idx: u32) -> &str {
        &self.nodes[idx as usize].tag
    }
    fn id(&self, idx: u32) -> Option<&str> {
        self.nodes[idx as usize].id.as_deref()
    }
    fn classes(&self, idx: u32) -> &[String] {
        &self.nodes[idx as usize].classes
    }
    fn pseudo_state(&self, idx: u32) -> PseudoState {
        self.nodes[idx as usize].pseudo_state
    }
    fn parent_idx(&self, idx: u32) -> Option<u32> {
        self.nodes[idx as usize].parent
    }
    fn child_count(&self, idx: u32) -> usize {
        self.nodes[idx as usize].children.len()
    }
    fn child_at(&self, idx: u32, position: usize) -> Option<u32> {
        self.nodes[idx as usize].children.get(position).copied()
    }
    fn attribute(&self, idx: u32, name: &str) -> Option<&str> {
        self.nodes[idx as usize]
            .attributes
            .iter()
            .find(|(attribute_name, _)| attribute_name.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
    /// Every attribute a test document carries was written on it, so the two
    /// answers are the same one. A mounted document is what separates them.
    fn authored_attribute(&self, idx: u32, name: &str) -> Option<&str> {
        self.attribute(idx, name)
    }
    fn inline_declarations(&self, idx: u32) -> &[Declaration] {
        &self.nodes[idx as usize].inline_style
    }
    fn presentation_declarations(&self, idx: u32) -> &[Declaration] {
        &self.nodes[idx as usize].presentation
    }
    fn is_checked(&self, idx: u32) -> bool {
        self.nodes[idx as usize].checked
    }
    fn is_disabled(&self, idx: u32) -> bool {
        crate::selector::is_control_disabled(self, idx, |dom, node| {
            dom.nodes[node as usize].disabled
                || matches!(dom.attribute(node, "disabled"), Some(v) if v != "false")
        })
    }
    fn is_enabled(&self, idx: u32) -> bool {
        crate::selector::is_control_enabled(self, idx)
    }
    fn is_read_write(&self, idx: u32) -> bool {
        crate::selector::is_control_read_write(self, idx, self.child_count(idx) == 0)
    }
    fn is_in_range(&self, idx: u32) -> bool {
        crate::selector::control_range_status(
            self.tag(idx),
            self.attribute(idx, "type"),
            self.attribute(idx, "min"),
            self.attribute(idx, "max"),
            self.attribute(idx, "value"),
        ) == Some(true)
    }
    fn is_out_of_range(&self, idx: u32) -> bool {
        crate::selector::control_range_status(
            self.tag(idx),
            self.attribute(idx, "type"),
            self.attribute(idx, "min"),
            self.attribute(idx, "max"),
            self.attribute(idx, "value"),
        ) == Some(false)
    }
    fn is_default(&self, idx: u32) -> bool {
        crate::selector::is_default_control(self, idx)
    }
    fn is_open(&self, idx: u32) -> bool {
        self.nodes[idx as usize].open || crate::selector::has_open_attribute(self, idx)
    }
    fn is_popover_open(&self, idx: u32) -> bool {
        self.nodes[idx as usize].popover_open && self.attribute(idx, "popover").is_some()
    }
    fn is_modal(&self, idx: u32) -> bool {
        self.nodes[idx as usize].modal && self.tag(idx) == "dialog"
    }
    /// A `menu` directly inside a `select` stands for the picker the compiler
    /// builds there.
    fn select_picker_owner(&self, idx: u32) -> Option<u32> {
        let parent = self.nodes[idx as usize].parent?;
        (self.tag(parent) == "select" && self.tag(idx) == "menu").then_some(parent)
    }
}

#[test]
fn specificity_ordering_id_beats_class_beats_type() {
    let css = r#"
            div { color: red; }
            .cls { color: green; }
            #myid { color: blue; }
        "#;
    let sheet = parse_stylesheet(css).unwrap();

    let dom = TestDom::single("div").with_id("myid").with_class("cls");

    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert!(
        (style.color.b - 1.0).abs() < 0.01,
        "ID selector should win: color should be blue, got {:?}",
        style.color
    );
}

#[test]
fn cascade_later_rule_wins() {
    let css = r#"
            .a { color: red; }
            .a { color: green; }
        "#;
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("a");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert!(
        (style.color.g - 0.502).abs() < 0.01,
        "Later rule should win: color should be green, got {:?}",
        style.color
    );
}

#[test]
fn important_overrides_specificity() {
    let css = r#"
            #myid { color: blue; }
            .cls { color: red !important; }
        "#;
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_id("myid").with_class("cls");

    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert!(
        (style.color.r - 1.0).abs() < 0.01,
        "!important should override higher specificity: got {:?}",
        style.color
    );
}

#[test]
fn inherited_properties_from_parent() {
    let css = r#"
            .parent { color: red; font-family: "Roboto"; }
        "#;
    let sheet = parse_stylesheet(css).unwrap();

    let parent_dom = TestDom::single("div").with_class("parent");
    let parent_style = resolve_style(&parent_dom, 0, None, std::slice::from_ref(&sheet));

    let child_dom = TestDom::single("span");
    let child_style = resolve_style(
        &child_dom,
        0,
        Some(&parent_style),
        std::slice::from_ref(&sheet),
    );

    assert!(
        (child_style.color.r - 1.0).abs() < 0.01,
        "color should inherit from parent: got {:?}",
        child_style.color
    );
    assert_eq!(
        child_style.font_family, "Roboto",
        "font-family should inherit from parent"
    );
}

#[test]
fn parses_font_family_fallback_list() {
    let css = r#"
            .text { font-family: "GraphicPixel", monospace; }
        "#;
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("text");
    let style = resolve_style(&dom, 0, None, &[sheet]);

    assert_eq!(style.font_family, "GraphicPixel,monospace");
}

#[test]
fn invalid_css_falls_back_to_initial() {
    let css = ".x { width: banana; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(
        style.width,
        LengthPercentageAuto::Auto,
        "Invalid value should fall back to initial"
    );
}

#[test]
fn ua_defaults_apply_when_no_author_rules() {
    // The UA stylesheet sets `body { margin: 8px; }`.
    // With no author rules, a "body" element should get margin 8px.
    let dom = TestDom::single("body");
    let style = resolve_style(&dom, 0, None, &[]);
    assert_eq!(
        style.margin.top,
        LengthPercentageAuto::Px(8.0),
        "UA margin-top should be 8px for body, got {:?}",
        style.margin.top
    );
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(8.0));
}

#[test]
fn ua_hides_document_metadata_elements() {
    for tag in ["head", "style", "script", "link", "meta", "title"] {
        let dom = TestDom::single(tag);
        let style = resolve_style(&dom, 0, None, &[]);
        assert_eq!(
            style.display,
            Display::None,
            "UA stylesheet should hide <{tag}>"
        );
    }
}

#[test]
fn author_overrides_ua_at_equal_specificity() {
    // UA: body { margin: 8px; }  (type selector, specificity = 1)
    // Author: body { margin: 0; } (type selector, specificity = 1)
    // Author origin wins.
    let css = "body { margin: 0; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("body");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(
        style.margin.top,
        LengthPercentageAuto::Px(0.0),
        "Author should override UA at equal specificity, got {:?}",
        style.margin.top
    );
}

#[test]
fn author_important_overrides_ua_important() {
    // If both UA and author have !important, author wins because
    // for !important declarations the cascade order is reversed in
    // the real CSS spec, but in our simplified model author origin
    // still sorts higher. Both being !important means the origin
    // tiebreaker applies: Author > UA.
    let css = "body { margin: 0 !important; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("body");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(
        style.margin.top,
        LengthPercentageAuto::Px(0.0),
        "Author !important should beat UA, got {:?}",
        style.margin.top
    );
}

#[test]
fn inline_style_overrides_author_stylesheet() {
    let css = ".x { color: red; width: 10px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div")
        .with_class("x")
        .with_inline_style("color: blue; width: 32px;");

    let style = resolve_style(&dom, 0, None, &[sheet]);

    assert!(
        (style.color.b - 1.0).abs() < 0.01,
        "inline color should override author stylesheet, got {:?}",
        style.color
    );
    assert_eq!(style.width, LengthPercentageAuto::Px(32.0));
}

#[test]
fn runtime_inline_style_property_overrides_style_attribute() {
    let dom = TestDom::single("div")
        .with_inline_style("width: 10px; color: red;")
        .with_presentation_property("width", "64px");

    let style = resolve_style(&dom, 0, None, &[]);

    assert_eq!(style.width, LengthPercentageAuto::Px(64.0));
    assert!(
        (style.color.r - 1.0).abs() < 0.01,
        "other inline style properties should remain active"
    );
}

#[test]
fn shorthand_expands_before_the_cascade_so_a_later_longhand_wins() {
    let sheet = parse_stylesheet(".x { margin: 4px; margin-left: 10px; }").unwrap();
    let dom = TestDom::single("div").with_class("x");

    let style = resolve_style(&dom, 0, None, &[sheet]);

    assert_eq!(style.margin.left, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(4.0));
}

/// A runtime override is the last word the cascade hears. It outranks an author
/// rule, an authored inline declaration, and an author declaration marked
/// `!important` -- otherwise a surface that wrote a value could not say what it
/// had just been told to say.
#[test]
fn a_runtime_override_outranks_author_declarations_important_ones_included() {
    let sheet =
        parse_stylesheet(".plain { width: 10px; } .loud { width: 20px !important; }").unwrap();

    let plain = TestDom::single("div")
        .with_class("plain")
        .with_inline_style("width: 30px;")
        .with_presentation_property("width", "64px");
    assert_eq!(
        resolve_style(&plain, 0, None, std::slice::from_ref(&sheet)).width,
        LengthPercentageAuto::Px(64.0)
    );

    let loud = TestDom::single("div")
        .with_class("loud")
        .with_presentation_property("width", "64px");
    assert_eq!(
        resolve_style(&loud, 0, None, &[sheet]).width,
        LengthPercentageAuto::Px(64.0),
        "an important author declaration does not outrank a runtime override"
    );
}

#[test]
fn runtime_longhand_overrides_a_shorthand_from_the_style_attribute() {
    // Authors write shorthands; the runtime only ever mutates longhands. The
    // shorthand is expanded first, so the longhand overrides just its own side.
    let dom = TestDom::single("div")
        .with_inline_style("margin: 4px;")
        .with_presentation_property("margin-left", "10px");

    let style = resolve_style(&dom, 0, None, &[]);

    assert_eq!(style.margin.left, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(4.0));
}
