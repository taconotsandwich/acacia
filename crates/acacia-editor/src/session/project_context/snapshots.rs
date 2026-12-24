use std::sync::Arc;

use super::super::{EditorSession, file_facts::FileFacts};
use crate::state::{
    EditorPanelSnapshot, InspectorField, SectionKind, SnapshotHandle, component_descriptor_matches_name,
    inspector_attribute_keys,
};

/// The note a component editor that has not opted in to multi-edit shows
/// above its read-only default rows while several nodes are selected.
const MULTI_EDIT_UNSUPPORTED: &str = "Multi-object editing is not supported by this custom editor.";

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static SNAPSHOT_BUILDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

impl EditorSession {
    /// The current panel snapshot, as an owned value.
    ///
    /// Building one publishes nothing: readers of [`Self::snapshot_handle`]
    /// see what the session publishes once a change is complete, through
    /// [`Self::publish_snapshot`], not every value someone built to read a
    /// field.
    pub fn snapshot(&self) -> EditorPanelSnapshot {
        self.build_snapshot(FileFacts::read(self))
    }

    /// A cheap, `Send + Sync` handle onto the latest published snapshot. Clone
    /// it to read the snapshot and its version from another thread.
    ///
    /// Handing out the handle publishes first. The handle is seeded at
    /// construction with the panel state alone, so without this a reader that
    /// only ever reads the handle would answer from a snapshot missing every
    /// session-owned field until the session happened to publish.
    pub fn snapshot_handle(&self) -> SnapshotHandle {
        self.publish_snapshot();
        self.snapshots.clone()
    }

    /// Build the current panel snapshot, publish it through the shared handle,
    /// and return the published value. The version rises on every call.
    pub fn publish_snapshot(&self) -> Arc<EditorPanelSnapshot> {
        self.follow_inspection_session();
        let snapshot = self.build_snapshot(FileFacts::read(self));
        self.snapshots.publish(snapshot)
    }

    /// Publish the current panel snapshot unless it says what the published
    /// one already does, and say whether it published. For a step that runs
    /// on every tick and may change nothing the panels show: readers compare
    /// a new version with the one before it, so an identical one costs each
    /// of them a whole comparison. The games are compared first, because a
    /// step that advanced one moved its frame.
    pub(in crate::session) fn publish_snapshot_if_changed(&self) -> bool {
        let snapshot = self.build_snapshot(FileFacts::read(self));
        let published = self.snapshots.read().snapshot;
        if snapshot.play_instances == published.play_instances && snapshot == *published {
            return false;
        }
        self.snapshots.publish(snapshot);
        true
    }

    /// How many panel snapshots sessions have built on this thread, for tests
    /// that check a path builds none.
    #[cfg(any(test, feature = "test-support"))]
    pub fn snapshot_builds() -> u64 {
        SNAPSHOT_BUILDS.with(std::cell::Cell::get)
    }

    pub(in crate::session) fn build_snapshot(&self, files: FileFacts) -> EditorPanelSnapshot {
        #[cfg(any(test, feature = "test-support"))]
        SNAPSHOT_BUILDS.with(|builds| builds.set(builds.get() + 1));
        let mut snapshot = self.workspace.state.snapshot();
        snapshot.presentation = self.presentation.clone();
        let search = self.presentation.inspector.settings_search.trim();
        if snapshot.inspector_target_type == "project-settings" && !search.is_empty() {
            let state = &self.workspace.state;
            snapshot
                .inspector_sections
                .retain(|section| state.settings_section_matches(section, search));
            snapshot.inspector_fields = snapshot
                .inspector_sections
                .iter()
                .flat_map(|section| section.fields.iter().cloned())
                .collect();
        }
        if snapshot.inspector_target_type == "node" && snapshot.inspector_selection_count > 1 {
            self.mark_custom_gui_fields_readonly_for_multi_select(&mut snapshot);
        }
        // The session owns both job lists. The shell's Jobs refresh hint feeds
        // the Tasks panel from `run_jobs`.
        snapshot.jobs = self.jobs();
        snapshot.run_jobs = self.run_jobs().to_vec();
        snapshot.component_editor_guis = self.component_editor_guis().to_vec();
        snapshot.script_reload_state = self.script_reload_state();
        snapshot.script_change_policy = self.script_change_policy();
        // Query routes are answered from the published snapshot alone, so every
        // session-owned fact a query reads has to travel with it.
        snapshot.play_session_state = self.play_session_state();
        snapshot.play_instances = self.play_instances();
        snapshot.play_focus = self.focused_play_instance();
        snapshot.play_cursor = self.play_cursor();
        snapshot.play_text_input = self.play_text_input();
        snapshot.play_input_state = self.play_input_snapshot();
        snapshot.play_input_error = self.play_input_error().map(str::to_owned);
        snapshot.play_input_trace_paused = self.play_input_trace_paused();
        snapshot.script_reload_locked = self.script_reload_locked();
        snapshot.console_collapse_enabled = self.console_collapse_enabled();
        snapshot.package_refresh_recovery_pending = self.package_refresh_recovery_pending();
        snapshot.package_refresh_recovery_message = if snapshot.package_refresh_recovery_pending {
            self.package_refresh_recovery_message()
        } else {
            String::new()
        };
        self.fill_query_facts(&mut snapshot);
        snapshot.outside_role = self.outside_role();
        self.domains.project(self, &mut snapshot);
        // What it shows from files the session does not own comes as read,
        // so a build from facts it already has touches no disk.
        files.fill(self, &mut snapshot);
        // Before the views: a preview can supply the panel one of them reads.
        self.project_previews(&mut snapshot);
        snapshot.log_panel = self.log_view.project(&snapshot);
        snapshot.animation_selection = self.animation_view.project(&snapshot);
        snapshot.timeline_selection = self.timeline_view.project(&snapshot);
        snapshot
    }

    /// Under multi-selection, the default rows of a component editor or the
    /// fields of a field drawer that has not opted in to multi-edit are
    /// read-only, and such an editor's section says why.
    fn mark_custom_gui_fields_readonly_for_multi_select(&self, snapshot: &mut EditorPanelSnapshot) {
        let editors = self.extensions.component_editors();
        let mut changed = false;
        for section in &mut snapshot.inspector_sections {
            let descriptor = match section.kind {
                SectionKind::Script => snapshot
                    .script_behaviors
                    .iter()
                    .find(|behavior| behavior.is_named(&section.component))
                    .map(|behavior| &behavior.descriptor),
                SectionKind::Component => snapshot
                    .component_descriptors
                    .iter()
                    .find(|descriptor| component_descriptor_matches_name(descriptor, &section.component)),
                SectionKind::Intrinsic | SectionKind::Transform => None,
            };
            let Some(descriptor) = descriptor else {
                continue;
            };
            let key = descriptor.key.as_str();
            if editors.has_editor(key) && !editors.editor_supports_multi_edit(key) {
                for field in &mut section.fields {
                    field.editable = false;
                }
                let mut notice = InspectorField::new(section.title.clone(), MULTI_EDIT_UNSUPPORTED, "");
                notice.component = section.component.clone();
                notice.is_script = section.kind == SectionKind::Script;
                // A script section opens with its header row.
                section.fields.insert(usize::from(notice.is_script), notice);
                changed = true;
                continue;
            }
            for field in &mut section.fields {
                if !field.editable {
                    continue;
                }
                let root = field
                    .field_key
                    .split(['.', '['])
                    .next()
                    .unwrap_or(field.field_key.as_str());
                let non_opted_in_drawer = descriptor
                    .fields
                    .iter()
                    .find(|candidate| candidate.name == root)
                    .and_then(|candidate| {
                        inspector_attribute_keys(candidate).find(|attribute| editors.has_field_drawer(attribute))
                    })
                    .is_some_and(|attribute| !editors.field_drawer_supports_multi_edit(attribute));
                if non_opted_in_drawer {
                    field.editable = false;
                    changed = true;
                }
            }
        }
        if changed {
            snapshot.inspector_fields = snapshot
                .inspector_sections
                .iter()
                .flat_map(|section| section.fields.iter().cloned())
                .collect();
        }
    }
}
