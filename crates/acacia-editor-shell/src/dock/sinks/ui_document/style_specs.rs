//! Which style properties the UI document inspector offers, and in what order.
//!
//! Only the grouping and the order are the shell's. What each property is --
//! its identifier, the control that edits it, the keywords it accepts, the
//! label it shows -- comes from the engine's style property registry through
//! [`acacia_editor::ui_style_properties`], so the inspector can never offer a
//! property the engine does not implement or edit one with the wrong control.

/// One inspector section of the UI style rows.
pub(super) struct UiStyleGroupSpec {
    pub(super) title: &'static str,
    pub(super) summary: &'static str,
    /// The registry's CSS names, longhand or shorthand, in the order the
    /// section shows them.
    pub(super) properties: &'static [&'static str],
}

pub(super) const UI_STYLE_GROUPS: &[UiStyleGroupSpec] = &[
    UiStyleGroupSpec {
        title: "Layout",
        summary: "Rect",
        properties: &[
            "display",
            "position",
            "width",
            "height",
            "min-width",
            "min-height",
            "max-width",
            "max-height",
            "left",
            "top",
            "right",
            "bottom",
            "margin",
            "padding",
            "flex-direction",
            "flex-wrap",
            "justify-content",
            "align-items",
            "flex-grow",
            "flex-shrink",
            "flex-basis",
            "gap",
            "container-type",
            "container-name",
        ],
    },
    UiStyleGroupSpec {
        title: "Visual",
        summary: "Graphic",
        properties: &[
            "color",
            "background-color",
            "background-image",
            "border-color",
            "border-width",
            "border-radius",
            "opacity",
            "box-shadow",
        ],
    },
    UiStyleGroupSpec {
        title: "Typography",
        summary: "Text",
        properties: &[
            "font-family",
            "font-size",
            "font-weight",
            "line-height",
            "text-align",
        ],
    },
    UiStyleGroupSpec {
        title: "Interaction",
        summary: "Input",
        properties: &["pointer-events", "cursor"],
    },
    UiStyleGroupSpec {
        title: "Content",
        summary: "Generated",
        properties: &["content"],
    },
    UiStyleGroupSpec {
        title: "Motion",
        summary: "Animate",
        properties: &[
            "transition-property",
            "transition-duration",
            "transition-timing-function",
            "transition-delay",
            "animation-name",
            "animation-duration",
            "animation-timing-function",
            "animation-delay",
            "animation-iteration-count",
            "animation-direction",
            "animation-fill-mode",
            "animation-play-state",
        ],
    },
];
