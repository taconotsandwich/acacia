//! The graph view's fixed stylesheet and the typed declarations its elements
//! carry.
//!
//! The projection builds a runtime document, so a computed position is a
//! parsed declaration, not a `style="…"` string something downstream would
//! have to parse again. The one stylesheet here is constant, parsed once per
//! process the way an external `.css` asset is.

use std::sync::LazyLock;

use acacia_ui_style::{
    parse_stylesheet, presentation_declaration, Color, CssProperty, Declaration, Stylesheet,
};

/// The graph view's stylesheet, parsed once.
pub(crate) fn stylesheet() -> Stylesheet {
    static STYLESHEET: LazyLock<Stylesheet> = LazyLock::new(|| {
        parse_stylesheet(GRAPH_VIEW_CSS).expect("the graph view stylesheet must parse")
    });
    STYLESHEET.clone()
}

/// One declaration, as an author writes it without `!important`.
pub(crate) fn declaration(property: CssProperty) -> Declaration {
    presentation_declaration(property)
}

/// The absolute box `left`, `top`, `width` and `height` describe.
pub(crate) fn box_rect(rect: [f32; 4]) -> Vec<Declaration> {
    vec![
        declaration(CssProperty::Left(px(rect[0]))),
        declaration(CssProperty::Top(px(rect[1]))),
        declaration(CssProperty::Width(px(rect[2]))),
        declaration(CssProperty::Height(px(rect[3]))),
    ]
}

/// A length in pixels the cascade can use as it is.
pub(crate) fn px(value: f32) -> acacia_ui_style::LengthPercentageAuto {
    acacia_ui_style::LengthPercentageAuto::Px(finite(value))
}

/// A length as a percentage of the containing block.
pub(crate) fn percent(value: f32) -> acacia_ui_style::LengthPercentageAuto {
    acacia_ui_style::LengthPercentageAuto::Percent(finite(value))
}

/// The four border-color longhands the `border-color` shorthand expands to.
pub(crate) fn border_color(color: Color) -> Vec<Declaration> {
    vec![
        declaration(CssProperty::BorderTopColor(color)),
        declaration(CssProperty::BorderRightColor(color)),
        declaration(CssProperty::BorderBottomColor(color)),
        declaration(CssProperty::BorderLeftColor(color)),
    ]
}

/// The color `components` name, clamped to the unit range.
pub(crate) fn color(components: [f32; 4]) -> Color {
    Color {
        r: components[0].clamp(0.0, 1.0),
        g: components[1].clamp(0.0, 1.0),
        b: components[2].clamp(0.0, 1.0),
        a: components[3].clamp(0.0, 1.0),
    }
}

/// A style value with no negative zero and no non-finite number: a projection
/// never hands the cascade a length it would have to guess at.
pub(crate) fn finite(value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

pub(crate) const GRAPH_VIEW_CSS: &str = r#"
html, body { width: 100%; height: 100%; margin: 0; overflow: hidden; }
body { background-color: #050505; color: #eeeeee; font-family: "JetBrains Mono"; }
.acacia-graph-view { position: relative; width: 100%; height: 100%; overflow: hidden; background-color: #050505; color: #eeeeee; }
.graph-topbar { position: absolute; left: 0; top: 0; width: 100%; height: 36px; padding-left: 12px; padding-right: 12px; display: flex; align-items: center; gap: 10px; background-color: #080808; border-bottom-width: 1px; border-bottom-color: #343434; }
.graph-title { font-size: 11px; font-weight: 600; color: #eeeeee; }
.graph-domain { font-size: 10px; color: #9a9a9a; }
.graph-view-readonly { margin-left: auto; margin-right: 22px; padding: 3px 7px; border-width: 1px; border-color: #343434; border-radius: 2px; color: #9a9a9a; font-size: 9px; }
.graph-board { position: absolute; left: 0; top: 0; width: 100%; height: 100%; overflow: hidden; background-color: #050505; }
.graph-group { position: absolute; padding: 8px; border-width: 1px; border-color: #343434; border-radius: 2px; background-color: #080808; color: #9a9a9a; font-size: 10px; }
.graph-edge { position: absolute; left: 0; top: 0; width: 100%; height: 100%; pointer-events: none; }
.graph-wire-segment { position: absolute; display: block; pointer-events: auto; border-radius: 2px; background-color: #777777; }
.graph-wire-segment.horizontal { height: 2px; }
.graph-wire-segment.vertical { width: 2px; }
.graph-note { position: absolute; padding: 8px; overflow: hidden; border-width: 1px; border-color: #505050; border-radius: 2px; background-color: #111111; color: #eeeeee; }
.graph-note strong { display: block; margin-bottom: 5px; font-size: 11px; }
.graph-note p { margin: 0; font-size: 10px; color: #9a9a9a; }
.graph-node { position: absolute; overflow: hidden; border-width: 1px; border-color: #343434; border-radius: 2px; background-color: #0a0a0a; }
.graph-node-header { height: 38px; padding-left: 9px; padding-right: 9px; display: flex; flex-direction: column; background-color: #111111; border-bottom-width: 1px; border-bottom-color: #343434; }
.graph-node-header strong { color: #eeeeee; font-size: 11px; line-height: 1.2; }
.graph-node-header small { color: #9a9a9a; font-size: 9px; line-height: 1.2; }
.graph-node-summary { position: absolute; left: 10px; right: 10px; bottom: 7px; margin: 0; overflow: hidden; color: #9a9a9a; font-size: 9px; }
.graph-port { position: absolute; left: 0; width: 100%; padding-left: 8px; padding-right: 8px; display: flex; align-items: center; gap: 6px; border-width: 0; background-color: transparent; color: #b8b8b8; font-size: 10px; }
.graph-port-output { flex-direction: row-reverse; text-align: right; }
.graph-port small { margin-left: auto; color: #777777; font-size: 8px; }
.graph-port-output small { margin-left: 0; margin-right: auto; }
.graph-port-dot { width: 8px; height: 8px; border-width: 1px; border-color: #9a9a9a; border-radius: 2px; background-color: #0c0c0c; }
.graph-variables { position: absolute; right: 10px; top: 46px; width: 178px; padding: 8px; border-width: 1px; border-color: #343434; border-radius: 2px; background-color: #0a0a0a; }
.graph-variables > strong { display: block; margin-bottom: 6px; color: #9a9a9a; font-size: 10px; }
.graph-variable { width: 100%; padding: 5px 6px; display: flex; justify-content: space-between; border-width: 0; border-radius: 2px; background-color: transparent; color: #eeeeee; font-size: 10px; text-align: left; }
.graph-variable small { color: #9a9a9a; }
.is-hovered { border-color: #505050; }
.is-selected { border-color: #eeeeee; }
.graph-edge.is-hovered .graph-wire-segment { background-color: #b8b8b8; }
.graph-edge.is-selected .graph-wire-segment { background-color: #eeeeee; height: 3px; }
.graph-edge.is-selected .graph-wire-segment.vertical { width: 3px; }
.graph-port.is-hovered .graph-port-dot { border-color: #b8b8b8; }
.graph-port.is-selected .graph-port-dot { border-color: #eeeeee; background-color: #181818; }
.telemetry-running { border-color: #b8b8b8; }
.telemetry-succeeded { border-color: #7f9a83; }
.telemetry-failed, .diagnostic-error { border-color: #b86d72; }
.diagnostic-warning { border-color: #aa956a; }
.graph-telemetry { position: absolute; left: 7px; right: 7px; bottom: 5px; min-height: 14px; display: flex; align-items: center; gap: 5px; color: #9a9a9a; font-size: 8px; pointer-events: none; }
.graph-status-dot { width: 6px; height: 6px; border-radius: 2px; background-color: #9a9a9a; }
.telemetry-succeeded .graph-status-dot { background-color: #7f9a83; }
.telemetry-failed .graph-status-dot, .diagnostic-error .graph-status-dot { background-color: #b86d72; }
.diagnostic-warning .graph-status-dot { background-color: #aa956a; }
.graph-progress { width: 34px; height: 3px; overflow: hidden; border-radius: 2px; background-color: #181818; }
.graph-progress > i { display: block; height: 100%; background-color: #b8b8b8; }
.graph-activity { height: 3px; border-radius: 2px; background-color: #777777; }
.graph-value-preview { overflow: hidden; color: #b8b8b8; }
.graph-diagnostic { overflow: hidden; color: #b8b8b8; }
"#;
