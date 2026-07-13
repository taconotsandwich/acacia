pub mod cascade;
pub mod computed;
pub mod parser;
pub mod property;
pub mod pseudo;
pub mod selector;

pub use cascade::StyleResolver;
pub use computed::ComputedStyle;
pub use parser::{
    parse_inline_declaration, parse_inline_style, parse_inline_style_with_diagnostics,
    parse_stylesheet, parse_stylesheet_with_diagnostics, CssDiagnostic, CssDropReason, CssLocation,
    Declaration, StyleParseError, StyleRule, Stylesheet,
};
pub use property::{
    AlignItems, BorderImage, BorderImageSliceValue, BorderImageWidthValue, BoxShadow, Color,
    Corners, CssProperty, Cursor, Display, FlexDirection, FlexWrap, GridLine, JustifyContent,
    LengthPercentage, LengthPercentageAuto, LineHeight, Overflow, PointerEvents, Position, Sides,
    TextAlign, TimingFunction, TrackSize, Transition, Visibility, ZIndex,
};
pub use pseudo::PseudoState;
pub use selector::DomAccess;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selector::DomAccess;

    struct TestDom {
        nodes: Vec<TestDomNode>,
    }

    struct TestDomNode {
        tag: String,
        id: Option<String>,
        classes: Vec<String>,
        inline_style: Option<String>,
        inline_style_properties: Vec<(String, String)>,
        pseudo_state: PseudoState,
        checked: bool,
        disabled: bool,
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
                    inline_style: None,
                    inline_style_properties: Vec::new(),
                    pseudo_state: PseudoState::empty(),
                    checked: false,
                    disabled: false,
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

        fn with_inline_style(mut self, style: &str) -> Self {
            self.nodes[0].inline_style = Some(style.to_owned());
            self
        }

        fn with_inline_style_property(mut self, property: &str, value: &str) -> Self {
            self.nodes[0]
                .inline_style_properties
                .push((property.to_owned(), value.to_owned()));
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
        fn children(&self, idx: u32) -> &[u32] {
            &self.nodes[idx as usize].children
        }
        fn inline_style(&self, idx: u32) -> Option<&str> {
            self.nodes[idx as usize].inline_style.as_deref()
        }
        fn inline_style_properties(&self, idx: u32) -> Vec<(String, String)> {
            self.nodes[idx as usize].inline_style_properties.clone()
        }
        fn is_checked(&self, idx: u32) -> bool {
            self.nodes[idx as usize].checked
        }
        fn is_disabled(&self, idx: u32) -> bool {
            self.nodes[idx as usize].disabled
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

        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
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
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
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

        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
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
        let parent_style =
            StyleResolver::resolve(&parent_dom, 0, None, std::slice::from_ref(&sheet));

        let child_dom = TestDom::single("span");
        let child_style = StyleResolver::resolve(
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
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

        assert_eq!(style.font_family, "GraphicPixel,monospace");
    }

    #[test]
    fn invalid_css_falls_back_to_initial() {
        let css = ".x { width: banana; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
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
        let style = StyleResolver::resolve(&dom, 0, None, &[]);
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
            let style = StyleResolver::resolve(&dom, 0, None, &[]);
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
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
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
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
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

        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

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
            .with_inline_style_property("width", "64px");

        let style = StyleResolver::resolve(&dom, 0, None, &[]);

        assert_eq!(style.width, LengthPercentageAuto::Px(64.0));
        assert!(
            (style.color.r - 1.0).abs() < 0.01,
            "other inline style properties should remain active"
        );
    }

    // -----------------------------------------------------------------------
    // Multi-node TestDom builder for selector matching tests
    // -----------------------------------------------------------------------

    impl TestDom {
        fn multi() -> TestDomBuilder {
            TestDomBuilder { nodes: Vec::new() }
        }
    }

    struct TestDomBuilder {
        nodes: Vec<TestDomNode>,
    }

    impl TestDomBuilder {
        fn add_node(
            &mut self,
            tag: &str,
            id: Option<&str>,
            classes: &[&str],
            parent: Option<u32>,
        ) -> u32 {
            let idx = self.nodes.len() as u32;
            self.nodes.push(TestDomNode {
                tag: tag.to_owned(),
                id: id.map(str::to_owned),
                classes: classes.iter().map(|c| (*c).to_owned()).collect(),
                inline_style: None,
                inline_style_properties: Vec::new(),
                pseudo_state: PseudoState::empty(),
                checked: false,
                disabled: false,
                parent,
                children: Vec::new(),
            });
            if let Some(p) = parent {
                self.nodes[p as usize].children.push(idx);
            }
            idx
        }

        fn set_pseudo(&mut self, idx: u32, ps: PseudoState) {
            self.nodes[idx as usize].pseudo_state = ps;
        }

        fn set_control(&mut self, idx: u32, checked: bool, disabled: bool) {
            self.nodes[idx as usize].checked = checked;
            self.nodes[idx as usize].disabled = disabled;
        }

        fn build(self) -> TestDom {
            TestDom { nodes: self.nodes }
        }
    }

    // -----------------------------------------------------------------------
    // Selector matching tests
    // -----------------------------------------------------------------------

    #[test]
    fn descendant_selector_matches_nested_element() {
        // DOM: html > body > div > span
        let mut b = TestDom::multi();
        let html = b.add_node("html", None, &[], None);
        let body = b.add_node("body", None, &[], Some(html));
        let div = b.add_node("div", None, &[], Some(body));
        let span = b.add_node("span", None, &[], Some(div));
        let dom = b.build();

        let css = "div span { color: red; }";
        let sheet = parse_stylesheet(css).unwrap();

        // span should match
        let span_style = StyleResolver::resolve(&dom, span, None, std::slice::from_ref(&sheet));
        assert!(
            (span_style.color.r - 1.0).abs() < 0.01,
            "span should get color:red from descendant selector, got {:?}",
            span_style.color
        );

        // div should NOT match
        let div_style = StyleResolver::resolve(&dom, div, None, &[sheet]);
        // div's color should be default (black from initial)
        assert!(
            div_style.color.r.abs() < 0.01,
            "div should NOT match 'div span', got {:?}",
            div_style.color
        );
    }

    #[test]
    fn child_selector_only_matches_direct_child() {
        // DOM: html > body > div > span (direct child) > nested_span
        let mut b = TestDom::multi();
        let html = b.add_node("html", None, &[], None);
        let body = b.add_node("body", None, &[], Some(html));
        let div = b.add_node("div", None, &[], Some(body));
        let span_direct = b.add_node("span", None, &[], Some(div));
        let span_nested = b.add_node("span", None, &[], Some(span_direct));
        let dom = b.build();

        let css = "div > span { color: blue; }";
        let sheet = parse_stylesheet(css).unwrap();

        // Direct child span should match
        let direct_style =
            StyleResolver::resolve(&dom, span_direct, None, std::slice::from_ref(&sheet));
        assert!(
            (direct_style.color.b - 1.0).abs() < 0.01,
            "direct child span should get color:blue, got {:?}",
            direct_style.color
        );

        // Nested span should NOT match (it's a grandchild of div)
        let nested_style = StyleResolver::resolve(&dom, span_nested, None, &[sheet]);
        assert!(
            nested_style.color.b.abs() < 0.01,
            "nested span should NOT match 'div > span', got {:?}",
            nested_style.color
        );
    }

    #[test]
    fn first_child_pseudo_class() {
        // DOM: div > span + span + span
        let mut b = TestDom::multi();
        let div = b.add_node("div", None, &[], None);
        let span1 = b.add_node("span", None, &[], Some(div));
        let span2 = b.add_node("span", None, &[], Some(div));
        let span3 = b.add_node("span", None, &[], Some(div));
        let dom = b.build();

        let css = "span:first-child { color: green; }";
        let sheet = parse_stylesheet(css).unwrap();

        let s1 = StyleResolver::resolve(&dom, span1, None, std::slice::from_ref(&sheet));
        assert!(
            (s1.color.g - 0.502).abs() < 0.01,
            "first span should get color:green, got {:?}",
            s1.color
        );

        let s2 = StyleResolver::resolve(&dom, span2, None, std::slice::from_ref(&sheet));
        assert!(
            s2.color.g.abs() < 0.01,
            "second span should NOT match :first-child, got {:?}",
            s2.color
        );

        let s3 = StyleResolver::resolve(&dom, span3, None, &[sheet]);
        assert!(
            s3.color.g.abs() < 0.01,
            "third span should NOT match :first-child, got {:?}",
            s3.color
        );
    }

    #[test]
    fn last_child_pseudo_class() {
        // DOM: div > span + span + span
        let mut b = TestDom::multi();
        let div = b.add_node("div", None, &[], None);
        let span1 = b.add_node("span", None, &[], Some(div));
        let span2 = b.add_node("span", None, &[], Some(div));
        let span3 = b.add_node("span", None, &[], Some(div));
        let dom = b.build();

        let css = "span:last-child { color: green; }";
        let sheet = parse_stylesheet(css).unwrap();

        let s1 = StyleResolver::resolve(&dom, span1, None, std::slice::from_ref(&sheet));
        assert!(
            s1.color.g.abs() < 0.01,
            "first span should NOT match :last-child, got {:?}",
            s1.color
        );

        let s2 = StyleResolver::resolve(&dom, span2, None, std::slice::from_ref(&sheet));
        assert!(
            s2.color.g.abs() < 0.01,
            "second span should NOT match :last-child, got {:?}",
            s2.color
        );

        let s3 = StyleResolver::resolve(&dom, span3, None, &[sheet]);
        assert!(
            (s3.color.g - 0.502).abs() < 0.01,
            "last span should get color:green, got {:?}",
            s3.color
        );
    }

    #[test]
    fn hover_pseudo_class() {
        let mut b = TestDom::multi();
        let btn = b.add_node("div", None, &["btn"], None);
        b.set_pseudo(btn, PseudoState::HOVER);
        let dom = b.build();

        let css = ".btn:hover { background-color: red; }";
        let sheet = parse_stylesheet(css).unwrap();

        let style = StyleResolver::resolve(&dom, btn, None, &[sheet]);
        assert!(
            (style.background_color.r - 1.0).abs() < 0.01,
            "hovered .btn should get background-color:red, got {:?}",
            style.background_color
        );
    }

    #[test]
    fn hover_pseudo_class_no_match_when_not_hovered() {
        let mut b = TestDom::multi();
        let btn = b.add_node("div", None, &["btn"], None);
        // No hover state set
        let dom = b.build();

        let css = ".btn:hover { background-color: red; }";
        let sheet = parse_stylesheet(css).unwrap();

        let style = StyleResolver::resolve(&dom, btn, None, &[sheet]);
        assert!(
            style.background_color.r.abs() < 0.01,
            "non-hovered .btn should NOT get hover styles, got {:?}",
            style.background_color
        );
    }

    #[test]
    fn checked_pseudo_class_matches_checked_control() {
        let css = ".toggle:checked { background-color: red; }";
        let sheet = parse_stylesheet(css).unwrap();

        let checked = TestDom::single("toggle")
            .with_class("toggle")
            .with_checked(true);
        let style = StyleResolver::resolve(&checked, 0, None, std::slice::from_ref(&sheet));
        assert!(
            (style.background_color.r - 1.0).abs() < 0.01,
            "checked .toggle should get background-color:red, got {:?}",
            style.background_color
        );

        let unchecked = TestDom::single("toggle").with_class("toggle");
        let style = StyleResolver::resolve(&unchecked, 0, None, &[sheet]);
        assert!(
            style.background_color.r.abs() < 0.01,
            "unchecked .toggle must NOT match :checked, got {:?}",
            style.background_color
        );
    }

    #[test]
    fn disabled_pseudo_class_matches_disabled_control() {
        let css = "input:disabled { opacity: 0.4; }";
        let sheet = parse_stylesheet(css).unwrap();

        let disabled = TestDom::single("input").with_disabled(true);
        let style = StyleResolver::resolve(&disabled, 0, None, std::slice::from_ref(&sheet));
        assert!(
            (style.opacity - 0.4).abs() < 0.01,
            "disabled input should get opacity:0.4, got {}",
            style.opacity
        );

        let enabled = TestDom::single("input");
        let style = StyleResolver::resolve(&enabled, 0, None, &[sheet]);
        assert!(
            (style.opacity - 1.0).abs() < 0.01,
            "enabled input must NOT match :disabled, got {}",
            style.opacity
        );
    }

    #[test]
    fn checked_and_disabled_compose_with_combinators() {
        // DOM: form > toggle(checked, disabled)
        let mut b = TestDom::multi();
        let form = b.add_node("form", None, &[], None);
        let toggle = b.add_node("toggle", None, &["t"], Some(form));
        b.set_control(toggle, true, true);
        let dom = b.build();

        let css = "form > .t:checked:disabled { background-color: red; }";
        let sheet = parse_stylesheet(css).unwrap();
        let style = StyleResolver::resolve(&dom, toggle, None, &[sheet]);
        assert!(
            (style.background_color.r - 1.0).abs() < 0.01,
            "a checked+disabled child should match the compound selector, got {:?}",
            style.background_color
        );
    }

    // -----------------------------------------------------------------------
    // visibility: parsing, defaults, and inheritance
    // -----------------------------------------------------------------------

    #[test]
    fn visibility_defaults_to_visible() {
        let dom = TestDom::single("div");
        let style = StyleResolver::resolve(&dom, 0, None, &[]);
        assert_eq!(style.visibility, Visibility::Visible);
    }

    #[test]
    fn visibility_hidden_applies() {
        let css = ".x { visibility: hidden; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        assert_eq!(style.visibility, Visibility::Hidden);
    }

    #[test]
    fn visibility_inherits_and_visible_child_reveals() {
        // A hidden parent passes `hidden` down; a child that sets
        // `visibility: visible` overrides the inherited value.
        let hidden_parent = {
            let dom = TestDom::single("div").with_inline_style("visibility: hidden;");
            StyleResolver::resolve(&dom, 0, None, &[])
        };
        assert_eq!(hidden_parent.visibility, Visibility::Hidden);

        // Child with no rules inherits `hidden`.
        let inheriting_child = TestDom::single("span");
        let child_style = StyleResolver::resolve(&inheriting_child, 0, Some(&hidden_parent), &[]);
        assert_eq!(
            child_style.visibility,
            Visibility::Hidden,
            "visibility should inherit from a hidden parent"
        );

        // Child that explicitly sets `visible` reveals itself.
        let revealing_child = TestDom::single("span").with_inline_style("visibility: visible;");
        let revealed = StyleResolver::resolve(&revealing_child, 0, Some(&hidden_parent), &[]);
        assert_eq!(
            revealed.visibility,
            Visibility::Visible,
            "an explicit `visibility: visible` child must reveal itself"
        );
    }

    // -----------------------------------------------------------------------
    // Shorthand expansion tests
    // -----------------------------------------------------------------------

    #[test]
    fn margin_shorthand_one_value() {
        let css = ".x { margin: 10px; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
        assert_eq!(style.margin.right, LengthPercentageAuto::Px(10.0));
        assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(10.0));
        assert_eq!(style.margin.left, LengthPercentageAuto::Px(10.0));
    }

    #[test]
    fn margin_shorthand_two_values() {
        let css = ".x { margin: 10px 20px; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
        assert_eq!(style.margin.right, LengthPercentageAuto::Px(20.0));
        assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(10.0));
        assert_eq!(style.margin.left, LengthPercentageAuto::Px(20.0));
    }

    #[test]
    fn margin_shorthand_three_values() {
        let css = ".x { margin: 10px 20px 30px; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
        assert_eq!(style.margin.right, LengthPercentageAuto::Px(20.0));
        assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(30.0));
        assert_eq!(style.margin.left, LengthPercentageAuto::Px(20.0));
    }

    #[test]
    fn margin_shorthand_four_values() {
        let css = ".x { margin: 10px 20px 30px 40px; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
        assert_eq!(style.margin.right, LengthPercentageAuto::Px(20.0));
        assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(30.0));
        assert_eq!(style.margin.left, LengthPercentageAuto::Px(40.0));
    }

    #[test]
    fn padding_shorthand_one_value() {
        let css = ".x { padding: 5px; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        assert_eq!(style.padding.top, LengthPercentage::Px(5.0));
        assert_eq!(style.padding.right, LengthPercentage::Px(5.0));
        assert_eq!(style.padding.bottom, LengthPercentage::Px(5.0));
        assert_eq!(style.padding.left, LengthPercentage::Px(5.0));
    }

    #[test]
    fn padding_shorthand_two_values() {
        let css = ".x { padding: 10px 20px; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        assert_eq!(style.padding.top, LengthPercentage::Px(10.0));
        assert_eq!(style.padding.right, LengthPercentage::Px(20.0));
        assert_eq!(style.padding.bottom, LengthPercentage::Px(10.0));
        assert_eq!(style.padding.left, LengthPercentage::Px(20.0));
    }

    #[test]
    fn padding_shorthand_three_values() {
        let css = ".x { padding: 10px 20px 30px; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        assert_eq!(style.padding.top, LengthPercentage::Px(10.0));
        assert_eq!(style.padding.right, LengthPercentage::Px(20.0));
        assert_eq!(style.padding.bottom, LengthPercentage::Px(30.0));
        assert_eq!(style.padding.left, LengthPercentage::Px(20.0));
    }

    #[test]
    fn padding_shorthand_four_values() {
        let css = ".x { padding: 10px 20px 30px 40px; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        assert_eq!(style.padding.top, LengthPercentage::Px(10.0));
        assert_eq!(style.padding.right, LengthPercentage::Px(20.0));
        assert_eq!(style.padding.bottom, LengthPercentage::Px(30.0));
        assert_eq!(style.padding.left, LengthPercentage::Px(40.0));
    }

    #[test]
    fn absolute_position_and_insets_resolve() {
        let css = ".x { position: absolute; left: 10px; top: 20%; right: auto; bottom: 0; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("x");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        assert_eq!(style.position, Position::Absolute);
        assert_eq!(style.inset.left, LengthPercentageAuto::Px(10.0));
        assert_eq!(style.inset.top, LengthPercentageAuto::Percent(20.0));
        assert_eq!(style.inset.right, LengthPercentageAuto::Auto);
        assert_eq!(style.inset.bottom, LengthPercentageAuto::Px(0.0));
    }

    // -----------------------------------------------------------------------
    // Invalid CSS fallback tests (additional cases)
    // -----------------------------------------------------------------------

    #[test]
    fn invalid_property_does_not_block_valid_ones() {
        let css = "div { width: banana; color: red; }";
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div");
        let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);
        // width should fall back to initial (Auto)
        assert_eq!(
            style.width,
            LengthPercentageAuto::Auto,
            "Invalid width value should fall back to Auto"
        );
        // color: red should still apply
        assert!(
            (style.color.r - 1.0).abs() < 0.01,
            "Valid color: red should still apply despite invalid width, got {:?}",
            style.color
        );
    }

    #[test]
    fn resolve_idempotent() {
        let css = r#"
            .box {
                display: flex;
                width: 200px;
                color: #336699;
                font-size: 14px;
                opacity: 0.8;
            }
        "#;
        let sheet = parse_stylesheet(css).unwrap();
        let dom = TestDom::single("div").with_class("box");

        let style1 = StyleResolver::resolve(&dom, 0, None, std::slice::from_ref(&sheet));
        let style2 = StyleResolver::resolve(&dom, 0, None, std::slice::from_ref(&sheet));

        assert_eq!(
            style1, style2,
            "Resolving twice should produce identical results"
        );
    }
}
