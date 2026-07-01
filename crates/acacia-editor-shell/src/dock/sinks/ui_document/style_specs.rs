#[derive(Clone, Copy)]
pub(super) enum UiStyleEditor {
    Text,
    Enum(&'static [&'static str]),
    Color,
}

#[derive(Clone, Copy)]
pub(super) struct UiStylePropertySpec {
    pub(super) label: &'static str,
    pub(super) property: &'static str,
    pub(super) editor: UiStyleEditor,
}

#[derive(Clone, Copy)]
pub(super) struct UiStyleGroupSpec {
    pub(super) title: &'static str,
    pub(super) summary: &'static str,
    pub(super) properties: &'static [UiStylePropertySpec],
}

const UI_DISPLAY_VARIANTS: &[&str] = &["block", "flex", "grid", "none"];
const UI_POSITION_VARIANTS: &[&str] = &["static", "relative", "absolute"];
const UI_FLEX_DIRECTION_VARIANTS: &[&str] = &["row", "column", "row-reverse", "column-reverse"];
const UI_FLEX_WRAP_VARIANTS: &[&str] = &["nowrap", "wrap", "wrap-reverse"];
const UI_JUSTIFY_VARIANTS: &[&str] = &[
    "flex-start",
    "flex-end",
    "center",
    "space-between",
    "space-around",
    "space-evenly",
];
const UI_ALIGN_VARIANTS: &[&str] = &["flex-start", "flex-end", "center", "stretch", "baseline"];
const UI_TEXT_ALIGN_VARIANTS: &[&str] = &["left", "center", "right", "justify"];
const UI_POINTER_EVENTS_VARIANTS: &[&str] = &["auto", "none"];
const UI_CURSOR_VARIANTS: &[&str] = &[
    "default",
    "pointer",
    "text",
    "grab",
    "grabbing",
    "not-allowed",
    "none",
];

const UI_LAYOUT_PROPERTIES: &[UiStylePropertySpec] = &[
    UiStylePropertySpec {
        label: "Display",
        property: "display",
        editor: UiStyleEditor::Enum(UI_DISPLAY_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Position",
        property: "position",
        editor: UiStyleEditor::Enum(UI_POSITION_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Width",
        property: "width",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Height",
        property: "height",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Min Width",
        property: "min-width",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Min Height",
        property: "min-height",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Max Width",
        property: "max-width",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Max Height",
        property: "max-height",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Left",
        property: "left",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Top",
        property: "top",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Right",
        property: "right",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Bottom",
        property: "bottom",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Margin",
        property: "margin",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Padding",
        property: "padding",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Flex Direction",
        property: "flex-direction",
        editor: UiStyleEditor::Enum(UI_FLEX_DIRECTION_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Flex Wrap",
        property: "flex-wrap",
        editor: UiStyleEditor::Enum(UI_FLEX_WRAP_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Justify Content",
        property: "justify-content",
        editor: UiStyleEditor::Enum(UI_JUSTIFY_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Align Items",
        property: "align-items",
        editor: UiStyleEditor::Enum(UI_ALIGN_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Flex Grow",
        property: "flex-grow",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Flex Shrink",
        property: "flex-shrink",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Flex Basis",
        property: "flex-basis",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Gap",
        property: "gap",
        editor: UiStyleEditor::Text,
    },
];

const UI_VISUAL_PROPERTIES: &[UiStylePropertySpec] = &[
    UiStylePropertySpec {
        label: "Color",
        property: "color",
        editor: UiStyleEditor::Color,
    },
    UiStylePropertySpec {
        label: "Background",
        property: "background-color",
        editor: UiStyleEditor::Color,
    },
    UiStylePropertySpec {
        label: "Background Image",
        property: "background-image",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Border Color",
        property: "border-color",
        editor: UiStyleEditor::Color,
    },
    UiStylePropertySpec {
        label: "Border Width",
        property: "border-width",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Border Radius",
        property: "border-radius",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Opacity",
        property: "opacity",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Box Shadow",
        property: "box-shadow",
        editor: UiStyleEditor::Text,
    },
];

const UI_TYPOGRAPHY_PROPERTIES: &[UiStylePropertySpec] = &[
    UiStylePropertySpec {
        label: "Font Family",
        property: "font-family",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Font Size",
        property: "font-size",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Font Weight",
        property: "font-weight",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Line Height",
        property: "line-height",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Text Align",
        property: "text-align",
        editor: UiStyleEditor::Enum(UI_TEXT_ALIGN_VARIANTS),
    },
];

const UI_INTERACTION_PROPERTIES: &[UiStylePropertySpec] = &[
    UiStylePropertySpec {
        label: "Pointer Events",
        property: "pointer-events",
        editor: UiStyleEditor::Enum(UI_POINTER_EVENTS_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Cursor",
        property: "cursor",
        editor: UiStyleEditor::Enum(UI_CURSOR_VARIANTS),
    },
];

pub(super) const UI_STYLE_GROUPS: &[UiStyleGroupSpec] = &[
    UiStyleGroupSpec {
        title: "Layout",
        summary: "Rect",
        properties: UI_LAYOUT_PROPERTIES,
    },
    UiStyleGroupSpec {
        title: "Visual",
        summary: "Graphic",
        properties: UI_VISUAL_PROPERTIES,
    },
    UiStyleGroupSpec {
        title: "Typography",
        summary: "Text",
        properties: UI_TYPOGRAPHY_PROPERTIES,
    },
    UiStyleGroupSpec {
        title: "Interaction",
        summary: "Input",
        properties: UI_INTERACTION_PROPERTIES,
    },
];
