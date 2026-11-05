use std::collections::HashSet;

use super::{FieldHints, foldout_key};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectorField {
    pub group: String,
    pub name: String,
    pub value: String,
    /// The number a number row holds at full precision, which `value` may
    /// round; empty for any other row.
    pub raw_value: String,
    /// Whether the UI should render an editable widget for this row. The
    /// intrinsic Transform rows and editable component fields opt in; read-only
    /// rows (Node Id/Parent/Order, scripts, non-inline field types) stay false.
    pub editable: bool,
    /// Stable key the editable widget passes back when committing an edit. For
    /// Transform rows this is "position"/"rotation"/"scale"; for component rows
    /// it is the descriptor field NAME. Empty for non-editable rows.
    pub field_key: String,
    /// Component key this row edits, equal to the descriptor name and the
    /// `node.components` table key. Empty for Transform/intrinsic rows, which
    /// routes the UI to `edit-transform-field` instead of `edit-component-field`.
    pub component: String,
    /// Which Slint widget renders this row: "bool", "enum", "text", vector
    /// kinds, "color", "asset", "node", or "none" (read-only). Derived from
    /// the field type.
    pub editor_kind: String,
    /// Variant labels for an "enum" row; empty otherwise.
    pub enum_variants: Vec<String>,
    pub option_values: Vec<String>,
    /// Whether this row edits a serialized C# script field rather than a
    /// component field. Script rows route commits through `edit-script-field`
    /// instead of `edit-component-field`; the `component` slot carries the
    /// script key. False for all intrinsic/Transform/component rows.
    pub is_script: bool,
    /// Whether this field's effective value differs from the node_asset baseline.
    /// Always false for nodes that are not part of a node instance.
    pub is_overridden: bool,
    /// The node_asset baseline value (formatted) shown when reverting an override;
    /// `None` unless `is_overridden` is true.
    pub revert_value: Option<String>,
    /// For an expanded array element row, the element's index in the array
    /// (`0`-based); the array-header row and every non-array row use `-1`. The
    /// shell pairs this with `field_key`'s `name[i]` path to route element edits.
    pub array_index: i32,
    /// Whether this indexed row belongs to a *fixed-size* array whose slot count
    /// is structural and cannot change (e.g. the 32 layer-name slots, where the
    /// slot index is the layer number). Such rows keep their indexed value widget
    /// but suppress the move-up/move-down/remove structure strip: reordering would
    /// silently remap layer semantics across the collision matrix and a slot
    /// cannot be deleted. False for variable-length component/script arrays, which
    /// keep the full structure-op affordances.
    pub fixed_size: bool,
    /// For an "asset" reference row, the descriptor key of the asset type the
    /// field expects (e.g. `"acacia.image.texture"`, `"Material"`), taken from asset-ref
    /// descriptors. Drives the reference picker's kind-aware filtering. `None`
    /// when the field accepts any asset (a bare asset ref, a material-slot
    /// reference, or a script reference) or for any non-asset row.
    pub asset_type: Option<String>,
    /// What the field's descriptor attributes ask of this row; empty for a
    /// row no descriptor field backs.
    pub hints: FieldHints,
}

impl InspectorField {
    pub fn new(
        group: impl Into<String>,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        Self {
            group: group.into(),
            name: name.into(),
            value: value.into(),
            raw_value: String::new(),
            editable: false,
            field_key: String::new(),
            component: String::new(),
            editor_kind: "none".to_string(),
            enum_variants: Vec::new(),
            option_values: Vec::new(),
            is_script: false,
            is_overridden: false,
            revert_value: None,
            array_index: -1,
            fixed_size: false,
            asset_type: None,
            hints: FieldHints::default(),
        }
    }

    /// Mark this row as an editable Transform row and attach the key its widget
    /// reports on commit. Leaves `component` empty so the UI routes the commit
    /// through `edit-transform-field`; Transform fields render as text.
    pub fn editable_with_key(mut self, key: &str) -> Self {
        self.editable = true;
        self.field_key = key.to_string();
        self.editor_kind = "text".to_string();
        self
    }

    /// Like [`InspectorField::editable_with_key`] but pins an explicit widget
    /// kind. The 2D Transform section uses this to render `vec2` Position/Scale
    /// rows and a scalar Rotation row, rather than the 3D `vec3`/`quat` shape the
    /// shell otherwise infers from a `position`/`rotation`/`scale` field key.
    pub fn editable_with_kind(mut self, key: &str, editor_kind: &str) -> Self {
        self.editable = true;
        self.field_key = key.to_string();
        self.editor_kind = editor_kind.to_string();
        self
    }
}

/// Where a dragged node lands relative to a drop target in the hierarchy. The
/// editor shell maps a drag-drop gesture's zone onto one of these; `move_node`
/// turns it into a parent change plus a sibling re-ordering in a single command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropPosition {
    /// Insert as the target's previous sibling (same parent as the target).
    Before,
    /// Insert as the last child of the target.
    Inside,
    /// Insert as the target's next sibling (same parent as the target).
    After,
}

/// What kind of inspector section a group of rows belongs to. Drives whether
/// the section header offers remove/reset actions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SectionKind {
    /// The read-only Node block (Id/Parent/Order).
    #[default]
    Intrinsic,
    /// The Transform block.
    Transform,
    /// An engine component.
    Component,
    /// An attached C# script.
    Script,
}

/// A collapsible group of inspector rows (one component, the Transform block,
/// etc.). Computed per selected node and flattened to rows for the UI.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectorSection {
    /// Header label (component display name, "Transform", script key, ...).
    pub title: String,
    /// Routing key (component/script name); empty for intrinsic/Transform.
    pub component: String,
    /// Stable per-section fold key (selection-independent, per component-type).
    pub fold_key: String,
    pub kind: SectionKind,
    pub fields: Vec<InspectorField>,
    /// Any field in this section is overridden (node_asset-instance rollup).
    pub is_modified: bool,
    /// The section can be removed (components) or detached (scripts).
    pub is_removable: bool,
    /// Whether this component participates in active queries.
    pub enabled: bool,
    /// Whether the section can be enabled and disabled: a script, or a
    /// component whose type declares enablement.
    pub enableable: bool,
    /// Whether the section is currently collapsed in the UI.
    pub collapsed: bool,
    /// The section's `Group` foldouts that are collapsed, each as the
    /// labels of the foldouts it sits in and its own, the outermost first.
    pub collapsed_foldouts: Vec<Vec<String>>,
    /// The component's editor icon name or a project asset path found on disk;
    /// `None` shows the default icon.
    pub icon: Option<String>,
    /// The component's documentation page, an absolute http(s) URL.
    pub help_url: Option<String>,
}

impl InspectorSection {
    /// A component's section over its own rows, which may be none: a marker
    /// component is a header alone.
    pub(super) fn component(
        title: &str,
        component: &str,
        fields: Vec<InspectorField>,
        collapsed: &HashSet<String>,
    ) -> Self {
        Self {
            title: title.to_string(),
            component: component.to_string(),
            fold_key: component.to_string(),
            kind: SectionKind::Component,
            is_modified: fields.iter().any(|field| field.is_overridden),
            collapsed_foldouts: collapsed_foldouts(component, &fields, collapsed),
            fields,
            is_removable: true,
            enabled: true,
            enableable: false,
            collapsed: collapsed.contains(component),
            icon: None,
            help_url: None,
        }
    }
}

pub fn is_transform_group(group: &str) -> bool {
    matches!(group, "Transform2D" | "Transform3D")
}

/// Per-field section routing: `(fold_key, title, component, kind, removable)`.
fn section_descriptor(field: &InspectorField) -> (String, String, String, SectionKind, bool) {
    if field.is_script {
        (
            format!("script:{}", field.component),
            field.group.clone(),
            field.component.clone(),
            SectionKind::Script,
            true,
        )
    } else if field.component.is_empty() {
        if field.group == "Node" {
            (
                "Node".to_string(),
                "Node".to_string(),
                String::new(),
                SectionKind::Intrinsic,
                false,
            )
        } else if is_transform_group(&field.group) {
            (
                field.group.clone(),
                field.group.clone(),
                String::new(),
                SectionKind::Transform,
                false,
            )
        } else {
            (
                field.group.clone(),
                field.group.clone(),
                String::new(),
                SectionKind::Intrinsic,
                false,
            )
        }
    } else {
        (
            field.component.clone(),
            field.group.clone(),
            field.component.clone(),
            SectionKind::Component,
            true,
        )
    }
}

/// Group an ordered flat row list into contiguous collapsible sections.
pub(super) fn group_fields_into_sections(
    fields: Vec<InspectorField>,
    collapsed: &HashSet<String>,
) -> Vec<InspectorSection> {
    let mut sections: Vec<InspectorSection> = Vec::new();
    for field in fields {
        let (fold_key, title, component, kind, is_removable) = section_descriptor(&field);
        let overridden = field.is_overridden;
        match sections.last_mut() {
            Some(section) if section.fold_key == fold_key => {
                section.is_modified |= overridden;
                section.fields.push(field);
            }
            _ => sections.push(InspectorSection {
                title,
                component,
                collapsed: collapsed.contains(&fold_key),
                fold_key,
                kind,
                fields: vec![field],
                is_modified: overridden,
                is_removable,
                enabled: true,
                enableable: false,
                collapsed_foldouts: Vec::new(),
                icon: None,
                help_url: None,
            }),
        }
    }
    for section in &mut sections {
        section.collapsed_foldouts =
            collapsed_foldouts(&section.fold_key, &section.fields, collapsed);
    }
    sections
}

/// The foldouts among `fields` that `collapsed` holds the fold keys of, in
/// the section `section` folds by.
pub(crate) fn collapsed_foldouts(
    section: &str,
    fields: &[InspectorField],
    collapsed: &HashSet<String>,
) -> Vec<Vec<String>> {
    let mut paths = Vec::<Vec<String>>::new();
    for path in fields.iter().map(|field| &field.hints.foldout) {
        for depth in 1..=path.len() {
            let foldout = &path[..depth];
            if !paths.iter().any(|folded| folded == foldout)
                && collapsed.contains(&foldout_key(section, foldout))
            {
                paths.push(foldout.to_vec());
            }
        }
    }
    paths
}
