//! What each inspector row shows, as Slint's `InspectorDataRow` picks its
//! delegate: a component section header, a UI document header, a field
//! group's foldout, a style or authoring section, the authoring-ids action,
//! the trailing action band, or a field editor.

use acacia_editor::presentation::inspector::{ArrayActions, FieldFeedback, InspectorRow};
use acacia_ui_mount::dom::UICollectionRow;

/// What the rows of one inspector target show beyond their own data.
#[derive(Clone, Copy, Default)]
pub struct RowContext {
    /// The target is a world node.
    pub node: bool,
    /// The target is an asset.
    pub asset: bool,
    /// Several nodes are selected; shared components edit across all targets.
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

/// What a row's editor kind makes it: the delegate Slint shows it with and,
/// for a field, the control that edits it.
#[derive(Clone, Copy)]
struct RowShape {
    section: bool,
    ui_section: bool,
    foldout: bool,
    style_section: bool,
    prepare: bool,
    actions: bool,
    ui_element: bool,
    gui: bool,
    field: bool,
    array: bool,
    toggle: bool,
    reference: bool,
    combo: bool,
    picker: bool,
    fixed: bool,
    /// How many axis boxes a vector or color field shows; 0 for any other.
    channels: usize,
}

impl RowShape {
    fn of(kind: &str) -> Self {
        let section = kind == "section-header";
        let ui_section = kind == "ui-section-header";
        let foldout = kind == "group-header";
        let style_section = matches!(kind, "ui-style-section" | "ui-authoring-section");
        let prepare = kind == "ui-authoring-action-row";
        let actions = kind == "inspector-actions";
        let ui_element = kind == "ui-element";
        let gui = kind == "component-gui";
        let reference = matches!(kind, "asset" | "node");
        let combo = matches!(kind, "enum" | "reference-type" | "ui-style-enum");
        Self {
            section,
            ui_section,
            foldout,
            style_section,
            prepare,
            actions,
            ui_element,
            gui,
            field: !(section || ui_section || foldout || style_section || prepare || actions || ui_element || gui),
            array: kind == "array-header",
            toggle: matches!(kind, "bool" | "toggle" | "node-asset-bool"),
            reference,
            combo,
            picker: reference || combo || kind == "flags",
            fixed: kind == "none",
            channels: match kind {
                "vec2" => 2,
                "vec3" | "euler" => 3,
                "vec4" | "quat" | "rgba" => 4,
                _ => 0,
            },
        }
    }

    /// The delegate the row shows with; a field that scrubs with the pointer
    /// gets the scrubbing label.
    fn class(self, scrubbable: bool) -> &'static str {
        if self.section {
            "section"
        } else if self.ui_section {
            "ui-section"
        } else if self.foldout {
            "foldout"
        } else if self.style_section {
            "ui-style"
        } else if self.prepare {
            "authoring-action"
        } else if self.actions {
            "actions"
        } else if self.ui_element {
            "ui-element"
        } else if self.gui {
            "component-gui"
        } else if scrubbable {
            "scrub"
        } else {
            ""
        }
    }

    /// Whether a field edits one value in a text box.
    fn scalar(self) -> bool {
        self.field
            && !self.array
            && !self.toggle
            && !self.picker
            && !self.ui_element
            && !self.fixed
            && self.channels == 0
    }

    /// What a picker field opens.
    fn picker_kind(self) -> &'static str {
        if self.combo {
            "combo"
        } else if self.reference {
            "reference"
        } else {
            "flags"
        }
    }
}

pub fn field_row(
    row: &InspectorRow,
    feedback: &FieldFeedback,
    cx: RowContext,
    card_slice: &str,
    scrub: Option<(Option<usize>, f64, &str)>,
    range_drag: Option<f32>,
    gui_height: f32,
) -> UICollectionRow {
    let kind = row.editor_kind.as_str();
    let shape = RowShape::of(kind);
    let section = shape.section;
    let structure = ArrayActions::new(row.array_index, row.fixed_size, row.editable, &row.value);
    let removable = section && cx.node && row.is_removable;
    let check = section && cx.node && row.enableable;
    let icon = section && cx.node;
    let help = section && !row.help_url.is_empty();
    let ranged = super::range::shows(row);
    let invalid = (feedback.stamp == row.stamp && !feedback.message.is_empty()) || !row.diagnostic.is_empty();
    let scrubbable = shape.field && super::scrub::scalar_scrubbable(row);
    let [axis_x, axis_y, axis_z, axis_w] = axis_labels(kind);
    let badge = section_badge(section, row, cx);
    let range_val = range_drag.unwrap_or_else(|| range_value(row, scrub));
    let swatch = row.swatch_color;
    let ui_row = UICollectionRow::new(&row.key)
        .text("kind", shape.class(scrubbable))
        .text("card-slice", card_slice)
        .number(
            "foldout-depth",
            if shape.field || shape.foldout {
                row.hints.foldout.len().min(4) as f64
            } else {
                0.0
            },
        )
        .text("header", header_class(removable, check, help))
        .text("field-state", field_state(invalid, row.is_overridden))
        .text("name", &row.name)
        .text(
            "name-tooltip",
            if row.diagnostic.is_empty() {
                &row.hints.tooltip
            } else {
                &row.diagnostic
            },
        )
        .text("axis-x", axis_x)
        .text("axis-y", axis_y)
        .text("axis-z", axis_z)
        .text("axis-w", axis_w)
        .flag("color", matches!(kind, "rgba" | "ui-style-color"))
        .text("swatch-class", if kind == "ui-style-color" { "css-color" } else { "" })
        .number("swatch-r", f64::from(swatch.red))
        .number("swatch-g", f64::from(swatch.green))
        .number("swatch-b", f64::from(swatch.blue))
        .number("swatch-a", f64::from(swatch.alpha) / 255.0)
        .text("value", scrubbed(scrub, None, &row.value))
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
                    acacia_node::EditorIcons::SCRIPT
                } else {
                    acacia_node::EditorIcons::DOCUMENT
                },
            ),
        )
        .text(
            "title-tone",
            if section && (!row.enabled || row.outside_role.is_some()) {
                "dim"
            } else {
                ""
            },
        )
        .text("outside-role", row.outside_role.as_deref().unwrap_or_default())
        .text("fold-tooltip", fold_tooltip(shape.foldout, row.collapsed))
        .text("tooltip", field_tooltip(kind, row))
        .flag("component-gui", shape.gui)
        .number("gui-height", f64::from(gui_height))
        .flag("collapsed", row.collapsed)
        .flag("expanded", !row.collapsed)
        .text("x", scrubbed(scrub, Some(0), &row.value_x))
        .text("y", scrubbed(scrub, Some(1), &row.value_y))
        .text("z", scrubbed(scrub, Some(2), &row.value_z))
        .text("w", scrubbed(scrub, Some(3), &row.value_w))
        .flag("editable", row.editable)
        .flag("readonly", !row.editable)
        .text("value-tone", value_tone(row.editable, ranged))
        .flag("range", ranged)
        .number("range-value", range_val.into())
        .text("value-tooltip", if kind == "none" { row.value.as_str() } else { "" })
        .text(
            "inputmode",
            if matches!(kind, "int" | "node-asset-int") {
                "numeric"
            } else {
                "text"
            },
        )
        .flag("section", section)
        .flag("accent", section && row.is_modified)
        .text("badge", badge)
        .flag("badge-visible", !badge.is_empty())
        .flag("modified", section && row.is_modified && !cx.asset)
        .flag("section-toggle", check)
        .flag("section-editable", check)
        .flag("section-enabled", row.enabled)
        .text("section-tooltip", section_tooltip(row))
        .flag("removable", removable)
        .flag("has-help", help)
        .flag("ui-section", shape.ui_section)
        .flag("foldout", shape.foldout)
        .flag("style-section", shape.style_section)
        .flag("ui-prepare", shape.prepare)
        .flag("actions", shape.actions)
        .flag("add-visible", cx.node)
        .flag("add-enabled", cx.can_add)
        .text(
            "add-tooltip",
            if cx.can_add {
                if cx.multi {
                    "Add a component or script to the selected nodes"
                } else {
                    "Add a component or script to the selected node"
                }
            } else {
                "No attachable components"
            },
        )
        .flag("multi-note", false)
        .flag("asset-actions", cx.asset)
        .flag("asset-enabled", cx.asset_selected)
        .flag("field", shape.field)
        .flag("scalar", shape.scalar())
        .flag("fixed", shape.fixed)
        .flag("ui-element", shape.ui_element)
        .flag("ui-selectable", !row.field_key.is_empty())
        .text("ui-element-state", if row.is_modified { "selected" } else { "" })
        .flag("ui-element-branch", row.fixed_size)
        .flag("toggle", shape.toggle)
        .flag("checked", row.value == "true")
        .flag("picker", shape.picker)
        .text("picker-kind", shape.picker_kind())
        .flag("picker-icon-visible", shape.reference)
        .text("picker-icon", reference_icon(kind, &row.icon_token))
        .flag("has-open", kind == "asset" && !row.raw_value.is_empty())
        .flag("vector", shape.channels > 0)
        .flag("z-visible", shape.channels >= 3)
        .flag("w-visible", shape.channels == 4)
        .flag("revert", row.is_overridden)
        .text("revert-tooltip", format!("Revert {}", row.name));
    crate::list_field::row(ui_row, &row.name, shape.array, shape.field, &structure)
}

/// What a value box shows: the text a pointer scrub previews while it drags
/// that box's `channel` (`None` for a scalar's own box), or the row's value.
fn scrubbed<'a>(scrub: Option<(Option<usize>, f64, &'a str)>, channel: Option<usize>, value: &'a str) -> &'a str {
    match scrub {
        Some((scrubbed, _, text)) if scrubbed == channel => text,
        _ => value,
    }
}

/// Where the range slider beside a scalar sits: at the number a scrub of
/// that scalar previews, or at the row's own value.
fn range_value(row: &InspectorRow, scrub: Option<(Option<usize>, f64, &str)>) -> f32 {
    match scrub {
        Some((None, number, _)) => row.hints.range.map_or_else(
            || super::range::fraction(row),
            |range| acacia_ui_controls::fraction_of_value(range.min as f32, range.max as f32, number as f32),
        ),
        _ => super::range::fraction(row),
    }
}

/// The badges a vector's axis boxes carry, channel letters for a color.
fn axis_labels(kind: &str) -> [&'static str; 4] {
    if kind == "rgba" {
        ["R", "G", "B", "A"]
    } else {
        ["X", "Y", "Z", "W"]
    }
}

/// How a field's name reads: flagged by a rejected edit or a diagnostic,
/// marked where its value differs from its node asset, plain otherwise.
fn field_state(invalid: bool, overridden: bool) -> &'static str {
    if invalid {
        "invalid"
    } else if overridden {
        "overridden"
    } else {
        ""
    }
}

/// What the fold arrow of a section or a group foldout does when pressed.
fn fold_tooltip(foldout: bool, collapsed: bool) -> &'static str {
    match (foldout, collapsed) {
        (false, true) => "Expand section",
        (false, false) => "Collapse section",
        (true, true) => "Expand group",
        (true, false) => "Collapse group",
    }
}

/// The tone of a field's value box: whether it takes edits and whether a
/// range slider shares its row.
fn value_tone(editable: bool, ranged: bool) -> &'static str {
    match (editable, ranged) {
        (true, false) => "",
        (false, false) => "readonly",
        (true, true) => "ranged",
        (false, true) => "ranged-readonly",
    }
}

/// The badge a section header shows: a script's, or an asset's import
/// settings; none for any other row.
fn section_badge(section: bool, row: &InspectorRow, cx: RowContext) -> &'static str {
    if section && row.script {
        "Script"
    } else if section && cx.asset && row.group == "Import" {
        "Import"
    } else {
        ""
    }
}

/// What a section header's enable toggle does.
fn section_tooltip(row: &InspectorRow) -> String {
    if row.enabled {
        format!("Disable {}", row.group)
    } else {
        format!("Enable {}", row.group)
    }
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
