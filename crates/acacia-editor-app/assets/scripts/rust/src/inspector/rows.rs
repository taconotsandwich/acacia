//! What each inspector row shows, as Slint's `InspectorDataRow` picks its
//! delegate: a component section header, a UI document header, a field
//! group's foldout, a style or authoring section, the authoring-ids action,
//! the trailing action band, or a field editor.

use acacia_editor::presentation::inspector::{ArrayActions, FieldFeedback, InspectorRow};
use acacia_ui_script::UiCollectionRow;

/// What the rows of one inspector target show beyond their own data.
#[derive(Clone, Copy, Default)]
pub struct RowContext {
    /// The target is a world node.
    pub node: bool,
    /// The target is an asset.
    pub asset: bool,
    /// Several nodes are selected; the rows show the last one picked.
    pub multi: bool,
    /// An asset is selected for the Open and Reimport buttons.
    pub asset_selected: bool,
    /// The node has components or scripts to add, or a script build to run.
    pub can_add: bool,
}

impl RowContext {
    /// Whether the row shows at all: the action band shows only for a node
    /// or an asset target.
    pub fn shows(&self, row: &InspectorRow) -> bool {
        row.editor_kind != "inspector-actions" || self.node || self.asset
    }
}

/// The class that indents a field row by the `Group` foldouts it sits in,
/// or a foldout's header by those around it and its own; four deep and more
/// share the deepest indent.
fn foldout_depth(depth: usize) -> String {
    match depth.min(4) {
        0 => String::new(),
        depth => format!("foldout-depth-{depth}"),
    }
}

pub fn field_row(
    row: &InspectorRow,
    feedback: &FieldFeedback,
    cx: RowContext,
    card_slice: &str,
    scrub: Option<(Option<usize>, f64, &str)>,
) -> UiCollectionRow {
    let kind = row.editor_kind.as_str();
    let channels = match kind {
        "vec2" => 2,
        "vec3" | "euler" => 3,
        "vec4" | "quat" | "rgba" => 4,
        _ => 0,
    };
    let section = kind == "section-header";
    let ui_section = kind == "ui-section-header";
    let foldout = kind == "group-header";
    let style_section = matches!(kind, "ui-style-section" | "ui-authoring-section");
    let prepare = kind == "ui-authoring-action-row";
    let actions = kind == "inspector-actions";
    let ui_element = kind == "ui-element";
    let gui = kind == "component-gui";
    let field = !(section || ui_section || foldout || style_section || prepare || actions || ui_element || gui);
    let array = kind == "array-header";
    let toggle = matches!(kind, "bool" | "toggle" | "node-asset-bool");
    let reference = matches!(kind, "asset" | "node");
    let combo = matches!(kind, "enum" | "reference-type" | "ui-style-enum");
    let picker = reference || combo || kind == "flags";
    let fixed = kind == "none";
    let structure = ArrayActions::new(row.array_index, row.fixed_size, row.editable, &row.value);
    let removable = section && cx.node && row.is_removable && !cx.multi;
    let check = section && cx.node && row.enableable;
    let icon = section && cx.node;
    let help = section && !row.help_url.is_empty();
    let ranged = super::range::shows(row);
    let invalid = (feedback.stamp == row.stamp && !feedback.message.is_empty()) || !row.diagnostic.is_empty();
    let scrubbable = field && super::scrub::scalar_scrubbable(row);
    let value_text = match scrub {
        Some((None, _, text)) => text,
        _ => row.value.as_str(),
    };
    let x_text = match scrub {
        Some((Some(0), _, text)) => text,
        _ => row.value_x.as_str(),
    };
    let y_text = match scrub {
        Some((Some(1), _, text)) => text,
        _ => row.value_y.as_str(),
    };
    let z_text = match scrub {
        Some((Some(2), _, text)) => text,
        _ => row.value_z.as_str(),
    };
    let w_text = match scrub {
        Some((Some(3), _, text)) => text,
        _ => row.value_w.as_str(),
    };
    let range_value = match scrub {
        Some((None, number, _)) => row.hints.range.map_or_else(
            || super::range::fraction(row),
            |range| acacia_ui_controls::fraction_of_value(range.min as f32, range.max as f32, number as f32),
        ),
        _ => super::range::fraction(row),
    };
    let ui_row = UiCollectionRow::new(&row.key)
        .text(
            "kind",
            if section {
                "section"
            } else if ui_section {
                "ui-section"
            } else if foldout {
                "foldout"
            } else if style_section {
                "ui-style"
            } else if prepare {
                "authoring-action"
            } else if actions {
                "actions"
            } else if ui_element {
                "ui-element"
            } else if gui {
                "component-gui"
            } else if scrubbable {
                "scrub"
            } else {
                ""
            },
        )
        .text("card-slice", card_slice)
        .text(
            "foldout-depth",
            if field || foldout {
                foldout_depth(row.hints.foldout.len())
            } else {
                String::new()
            },
        )
        .text("header", header_class(removable, check, help))
        .text(
            "field-state",
            if invalid {
                "invalid"
            } else if row.is_overridden {
                "overridden"
            } else {
                ""
            },
        )
        .text("name", &row.name)
        .text(
            "name-tooltip",
            if row.diagnostic.is_empty() {
                &row.hints.tooltip
            } else {
                &row.diagnostic
            },
        )
        .text("axis-x", if kind == "rgba" { "R" } else { "X" })
        .text("axis-y", if kind == "rgba" { "G" } else { "Y" })
        .text("axis-z", if kind == "rgba" { "B" } else { "Z" })
        .text("axis-w", if kind == "rgba" { "A" } else { "W" })
        .flag("color", matches!(kind, "rgba" | "ui-style-color"))
        .text("swatch-class", if kind == "ui-style-color" { "css-color" } else { "" })
        .text("value", value_text)
        .text("section-title", &row.group)
        // A node's section shows its component's icon before the title, or
        // the icon the Add Component picker shows for its kind.
        .flag("icon-visible", icon)
        .text("fold-class", if icon { "has-icon" } else { "" })
        .text(
            "default-icon",
            crate::component_icons::token(
                &row.icon_path,
                if row.script {
                    acacia_script_rs::EditorIcons::SCRIPT
                } else {
                    acacia_script_rs::EditorIcons::DOCUMENT
                },
            ),
        )
        .text("title-tone", if section && !row.enabled { "dim" } else { "" })
        .text(
            "fold-tooltip",
            match (foldout, row.collapsed) {
                (false, true) => "Expand section",
                (false, false) => "Collapse section",
                (true, true) => "Expand group",
                (true, false) => "Collapse group",
            },
        )
        .text("tooltip", field_tooltip(kind, row))
        .flag("component-gui", gui)
        .flag("collapsed", row.collapsed)
        .flag("expanded", !row.collapsed)
        .text("x", x_text)
        .text("y", y_text)
        .text("z", z_text)
        .text("w", w_text)
        .flag("editable", row.editable)
        .flag("readonly", !row.editable)
        .text(
            "value-tone",
            match (row.editable, ranged) {
                (true, false) => "",
                (false, false) => "readonly",
                (true, true) => "ranged",
                (false, true) => "ranged-readonly",
            },
        )
        .flag("range", ranged)
        .number("range-value", range_value.into())
        .text("value-tooltip", if kind == "none" { row.value.as_str() } else { "" })
        .flag("digits-only", matches!(kind, "int" | "node-asset-int"))
        .flag("section", section)
        .flag("accent", section && row.is_modified)
        .text(
            "badge",
            if section && row.script {
                "Script"
            } else if section && cx.asset && row.group == "Import" {
                "Import"
            } else {
                ""
            },
        )
        .flag(
            "badge-visible",
            section && (row.script || (cx.asset && row.group == "Import")),
        )
        .flag("modified", section && row.is_modified && !cx.asset)
        .flag("section-toggle", check)
        .flag("section-editable", check && !cx.multi)
        .flag("section-enabled", row.enabled)
        .text(
            "section-tooltip",
            if cx.multi {
                String::from("Multiple nodes selected")
            } else if row.enabled {
                format!("Disable {}", row.group)
            } else {
                format!("Enable {}", row.group)
            },
        )
        .flag("removable", removable)
        .flag("has-help", help)
        .flag("ui-section", ui_section)
        .flag("foldout", foldout)
        .flag("style-section", style_section)
        .flag("ui-prepare", prepare)
        .flag("actions", actions)
        .flag("add-visible", cx.node && !cx.multi)
        .flag("add-enabled", cx.can_add)
        .text(
            "add-tooltip",
            if cx.can_add {
                "Add a component or script to the selected node"
            } else {
                "No attachable components"
            },
        )
        .flag("multi-note", cx.node && cx.multi)
        .flag("asset-actions", cx.asset)
        .flag("asset-enabled", cx.asset_selected)
        .flag("field", field)
        .flag(
            "scalar",
            field && !array && !toggle && !picker && !ui_element && !fixed && channels == 0,
        )
        .flag("fixed", fixed)
        .flag("ui-element", ui_element)
        .flag("ui-selectable", !row.field_key.is_empty())
        .text("ui-element-state", if row.is_modified { "selected" } else { "" })
        .text("ui-element-depth", format!("depth-{}", row.array_index.clamp(0, 16)))
        .flag("ui-element-branch", row.fixed_size)
        .flag("toggle", toggle)
        .flag("checked", row.value == "true")
        .flag("picker", picker)
        .text(
            "picker-kind",
            if combo {
                "combo"
            } else if reference {
                "reference"
            } else {
                "flags"
            },
        )
        .flag("picker-icon-visible", reference)
        .text("picker-icon", reference_icon(kind, &row.icon_token))
        .flag("has-open", kind == "asset" && !row.raw_value.is_empty())
        .flag("vector", channels > 0)
        .flag("z-visible", channels >= 3)
        .flag("w-visible", channels == 4)
        .flag("revert", row.is_overridden)
        .text("revert-tooltip", format!("Revert {}", row.name));
    crate::list_field::row(ui_row, &row.name, array, field, &structure)
}

/// The class that makes room for a section header's buttons, which sit from
/// the right edge in this order: the component menu, the enable toggle and
/// the help button.
fn header_class(menu: bool, check: bool, help: bool) -> String {
    let shown = [(menu, "menu"), (check, "check"), (help, "help")]
        .into_iter()
        .filter_map(|(shown, name)| shown.then_some(name))
        .collect::<Vec<_>>();
    if shown.is_empty() {
        String::new()
    } else {
        format!("has-{}", shown.join("-"))
    }
}

/// The glyph a reference field leads with, as Slint's field picks it: the
/// accepted asset kind's icon, the untyped folder for an any-asset slot, or the
/// info glyph for a node slot.
fn reference_icon<'a>(kind: &str, token: &'a str) -> &'a str {
    match (kind, token) {
        ("node", _) => "info",
        ("asset", "") => "folder",
        (
            "asset",
            "circle-stack" | "photo" | "cube" | "musical-note" | "film" | "video-camera" | "swatch" | "globe-alt"
            | "document-text" | "map" | "rectangle-group" | "light-bulb",
        ) => token,
        ("asset", _) => "document",
        _ => "",
    }
}

/// What hovering a field's control says, as Slint's field editors do: what
/// pressing it does to the field, or only the field's name where the field
/// cannot be changed.
fn field_tooltip(kind: &str, row: &InspectorRow) -> String {
    let verb = match kind {
        "bool" | "toggle" | "node-asset-bool" => "Toggle",
        "flags" => "Edit",
        _ => "Choose",
    };
    if row.editable {
        format!("{verb} {}", row.name)
    } else {
        row.name.clone()
    }
}
