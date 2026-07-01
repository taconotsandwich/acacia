use crate::service::{EditorCommandResult, EditorRefreshHint, EditorService};

#[path = "nodes/components.rs"]
mod components;
#[path = "nodes/hierarchy.rs"]
mod hierarchy;
#[path = "nodes/instances.rs"]
mod instances;
#[path = "nodes/script_fields.rs"]
mod script_fields;
#[path = "nodes/transforms.rs"]
mod transforms;

impl EditorService {
    /// Toggle an inspector section's collapsed state. Pure UI state: returns an
    /// Inspector-only refresh and is never pushed to the undo history.
    pub fn toggle_section_fold(&mut self, fold_key: &str) -> EditorCommandResult {
        self.state.toggle_section_fold(fold_key);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    /// Collapse or expand all inspector sections of the selected node.
    pub fn set_all_sections_folded(&mut self, collapsed: bool) -> EditorCommandResult {
        self.state.set_all_sections_folded(collapsed);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    pub fn set_inspector_locked(&mut self, locked: bool) -> EditorCommandResult {
        self.state.set_inspector_locked(locked);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    pub fn set_inspector_debug(&mut self, debug: bool) -> EditorCommandResult {
        self.state.set_inspector_debug(debug);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }
}
