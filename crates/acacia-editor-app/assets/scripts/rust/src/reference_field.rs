//! The searchable asset and node reference control. The field popup lists what a
//! `ReferenceField` takes and hands the choice to its `ReferenceTarget`, so a
//! panel edits a reference by naming where the value lives; the staleness check
//! and the transaction stay the target's.

use std::sync::Arc;

use acacia_editor::{
    presentation::{TreeView, options},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;

/// Where a reference field's value lives.
pub(crate) trait ReferenceTarget: Send + Sync {
    /// Whether the edit the picker opened for still applies.
    fn current(&self, snapshot: &EditorPanelSnapshot) -> bool;
    /// Commits the chosen value, refusing a stale edit; an empty value clears the
    /// reference.
    fn commit(&self, session: &SessionHandle, value: &str) -> Result<(), String>;
}

#[derive(Clone)]
pub(crate) struct ReferenceField {
    /// What the field takes: "asset" or "node".
    pub kind: String,
    /// The asset kind or node component the options narrow to, empty for all.
    pub filter: String,
    /// The value the field holds, marked in the list.
    pub value: String,
    pub target: Arc<dyn ReferenceTarget>,
}

/// One row of a field popup.
pub(crate) struct OptionRow {
    pub key: String,
    pub label: String,
    pub kind: String,
    pub path: String,
    pub icon: &'static str,
    pub icon_path: String,
    /// "current" for the field's value, "none" or "none-current" for the
    /// leading None leaf, "checked" for a set layer bit, "folder" for a
    /// folder branch; "group" for an Add Component group header and
    /// "grouped" for a component listed under one.
    pub state: &'static str,
    pub depth: i32,
    /// Whether a folder branch is expanded; `None` for a leaf.
    pub folder: Option<bool>,
}

impl ReferenceField {
    pub fn options(&self, snapshot: &EditorPanelSnapshot, view: &TreeView) -> Vec<OptionRow> {
        options::reference_options(
            snapshot,
            &self.kind,
            &self.filter,
            &view.filter,
            &view.collapsed,
        )
        .into_iter()
        .map(|option| {
            let none = !option.is_folder && option.value.is_empty();
            let current = !option.is_folder && option.value == self.value;
            OptionRow {
                key: if option.is_folder {
                    format!("folder\n{}", option.value)
                } else {
                    format!("value\n{}", option.value)
                },
                icon: if option.is_folder {
                    "folder"
                } else if none {
                    ""
                } else if !option.path.is_empty() || !option.kind.is_empty() {
                    "document"
                } else {
                    "info"
                },
                icon_path: String::new(),
                state: match (none, current) {
                    _ if option.is_folder => "folder",
                    (true, true) => "none-current",
                    (true, false) => "none",
                    (false, true) => "current",
                    (false, false) => "",
                },
                label: option.label,
                kind: option.kind,
                path: option.path,
                depth: option.depth,
                folder: option.is_folder.then_some(option.expanded),
            }
        })
        .collect()
    }
}
