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
