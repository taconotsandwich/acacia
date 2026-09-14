impl From<acacia_editor::presentation::options::ComponentOptionRow> for crate::ComponentOptionRow {
    fn from(row: acacia_editor::presentation::options::ComponentOptionRow) -> Self {
        Self {
            name: row.name.into(),
            path: row.path.into(),
            kind: row.kind.into(),
            value: row.value.into(),
        }
    }
}

impl From<acacia_editor::presentation::options::ReferenceOptionRow> for crate::ReferenceOptionRow {
    fn from(row: acacia_editor::presentation::options::ReferenceOptionRow) -> Self {
        Self {
            label: row.label.into(),
            value: row.value.into(),
            path: row.path.into(),
            kind: row.kind.into(),
            depth: row.depth,
            is_folder: row.is_folder,
            expanded: row.expanded,
            has_children: row.has_children,
        }
    }
}

impl From<acacia_editor::presentation::assets::FolderRow> for crate::FolderRow {
    fn from(row: acacia_editor::presentation::assets::FolderRow) -> Self {
        Self {
            path: row.path.into(),
            name: row.name.into(),
            depth: row.depth,
            asset_count: row.asset_count,
            selected: row.selected,
        }
    }
}

impl From<acacia_editor::presentation::inspector::InspectorRow> for crate::InspectorRow {
    fn from(row: acacia_editor::presentation::inspector::InspectorRow) -> Self {
        Self {
            stamp: row.stamp.into(),
            group: row.group.into(),
            name: row.name.into(),
            value: row.value.into(),
            editable: row.editable,
            field_key: row.field_key.into(),
            component: row.component.into(),
            editor_kind: row.editor_kind.into(),
            script: row.script,
            variants: super::vec_model(row.variants.into_iter().map(Into::into).collect()),
            option_values: super::vec_model(
                row.option_values.into_iter().map(Into::into).collect(),
            ),
            value_x: row.value_x.into(),
            value_y: row.value_y.into(),
            value_z: row.value_z.into(),
            value_w: row.value_w.into(),
            field_key_x: row.field_key_x.into(),
            field_key_y: row.field_key_y.into(),
            field_key_z: row.field_key_z.into(),
            field_key_w: row.field_key_w.into(),
            swatch_color: slint::Color::from_argb_u8(
                row.swatch_color.alpha,
                row.swatch_color.red,
                row.swatch_color.green,
                row.swatch_color.blue,
            ),
            raw_value: row.raw_value.into(),
            selected_index: row.selected_index,
            is_overridden: row.is_overridden,
            revert_value: row.revert_value.into(),
            is_modified: row.is_modified,
            collapsed: row.collapsed,
            is_removable: row.is_removable,
            enabled: row.enabled,
            array_index: row.array_index,
            fixed_size: row.fixed_size,
            asset_type: row.asset_type.into(),
            icon_token: row.icon_token.into(),
        }
    }
}
