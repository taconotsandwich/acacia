use crate::cascade::{StyleContext, StyleResolver};
use crate::media::MediaEnvironment;
use crate::parser::parse_stylesheet_with_diagnostics;
use crate::pseudo::PseudoState;
use crate::selector::DomAccess;
use crate::specified::Declaration;
use acacia_core::engine::EntityBits;
use acacia_core::{Color, Entity};

struct SingleDivDom {
    classes: Vec<String>,
    inline: Vec<Declaration>,
}

impl DomAccess for SingleDivDom {
    fn tag(&self, _node: Entity) -> &str {
        "div"
    }
    fn id(&self, _node: Entity) -> Option<&str> {
        None
    }
    fn classes(&self, _node: Entity) -> &[String] {
        &self.classes
    }
    fn attribute(&self, _node: Entity, _name: &str) -> Option<&str> {
        None
    }
    fn pseudo_state(&self, _node: Entity) -> PseudoState {
        PseudoState::empty()
    }
    fn parent_idx(&self, _node: Entity) -> Option<Entity> {
        None
    }
    fn child_count(&self, _node: Entity) -> usize {
        0
    }
    fn child_at(&self, _node: Entity, _position: usize) -> Option<Entity> {
        None
    }
    fn inline_declarations(&self, _node: Entity) -> &[Declaration] {
        &self.inline
    }
}

fn resolve_color(css_sheets: &[&str], inline_css: &str) -> Color {
    let mut sheets = Vec::new();
    for css in css_sheets {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
        sheets.push(sheet);
    }
    let dom = SingleDivDom {
        classes: vec!["target".to_owned()],
        inline: crate::parse_inline_style(inline_css),
    };
    StyleResolver::resolve(
        &dom,
        Entity::new(0, 1),
        None,
        &sheets,
        StyleContext::on(MediaEnvironment::default()),
    )
    .color
}

#[test]
fn layer_statement_orders_blocks_and_unlayered_beats_layers() {
    let color = resolve_color(
        &[r#"
            @layer base, theme;
            @layer theme { div.target { color: #00ff00; } }
            @layer base { #nope, div.target.target.target { color: #ff0000; } }
        "#],
        "",
    );
    assert_eq!(color, Color::new(0.0, 1.0, 0.0, 1.0));

    let unlayered = resolve_color(
        &[r#"
            @layer high { div.target.target { color: #ff0000; } }
            div { color: #0000ff; }
        "#],
        "",
    );
    assert_eq!(unlayered, Color::new(0.0, 0.0, 1.0, 1.0));
}

#[test]
fn layer_important_inverts_order_including_inline_style() {
    let color = resolve_color(
        &[r#"
            @layer a, b;
            @layer a { div { color: #ff0000 !important; } }
            @layer b { div.target { color: #00ff00 !important; } }
            div.target { color: #0000ff !important; }
        "#],
        "color: #ffff00 !important",
    );
    assert_eq!(color, Color::new(1.0, 0.0, 0.0, 1.0));
}

#[test]
fn layer_nested_dot_names_and_parent_unlayered() {
    let sub_loses_to_parent = resolve_color(
        &[r#"
            @layer a.sub { div.target { color: #ff0000; } }
            @layer a { div { color: #00ff00; } }
        "#],
        "",
    );
    assert_eq!(sub_loses_to_parent, Color::new(0.0, 1.0, 0.0, 1.0));

    let nested_order = resolve_color(
        &[r#"
            @layer outer {
                @layer first, second;
                @layer second { div { color: #0000ff; } }
                @layer first { div.target { color: #ff0000; } }
            }
        "#],
        "",
    );
    assert_eq!(nested_order, Color::new(0.0, 0.0, 1.0, 1.0));
}

#[test]
fn anonymous_layers_are_distinct_and_ordered_by_position() {
    let color = resolve_color(
        &[r#"
            @layer { div.target.target { color: #ff0000; } }
            @layer { div { color: #00ff00; } }
        "#],
        "",
    );
    assert_eq!(color, Color::new(0.0, 1.0, 0.0, 1.0));

    let across_sheets = resolve_color(
        &[
            "@layer { div.target.target { color: #ff0000; } }",
            "@layer { div { color: #0000ff; } }",
        ],
        "",
    );
    assert_eq!(across_sheets, Color::new(0.0, 0.0, 1.0, 1.0));
}

#[test]
fn layer_order_is_shared_across_stylesheets() {
    let color = resolve_color(
        &[
            "@layer base, components;",
            "@layer components { div { color: #00ff00; } }",
            "@layer base { div.target { color: #ff0000; } }",
        ],
        "",
    );
    assert_eq!(color, Color::new(0.0, 1.0, 0.0, 1.0));
}

#[test]
fn false_supports_does_not_declare_layers() {
    let color = resolve_color(
        &[r#"
            @supports (unknown-prop: 1px) {
                @layer b, a;
            }
            @layer a { div { color: #ff0000; } }
            @layer b { div { color: #00ff00; } }
        "#],
        "",
    );
    assert_eq!(color, Color::new(0.0, 1.0, 0.0, 1.0));
}
