//! The shared reference and list controls on property rows. A row's target pins
//! the revision the surface showed, so an edit made against an older document is
//! refused rather than applied to whatever the row holds now.

use crate::snapshot::GraphSnapshot;
use std::sync::Arc;

use crate::{
    graph_projection::{GraphPropertyProjection, list_element},
    graph_surface::commands,
};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::UiActionEvent;
use acacia_ui_api::{UiActionPayloadData, UiElementId, UiEventId, UiEventPhase};

use super::{
    Graph,
    editing::{Target, commit_edit, commit_value},
};
use acacia_editor_ui::{
    list_field,
    reference_field::{ReferenceField, ReferenceTarget},
};

struct PropertyReference(Target);

impl ReferenceTarget for PropertyReference {
    fn current(&self, snapshot: &EditorPanelSnapshot) -> bool {
        snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .is_some_and(|graph| self.0.current(graph))
    }

    fn commit(&self, session: &SessionHandle, value: &str) -> Result<(), String> {
        commit_value(self.0.clone(), value.to_owned(), session)
    }
}

impl Graph {
    pub(super) fn shown_property(
        &self,
        event: &UiActionEvent,
    ) -> Option<(&GraphPropertyProjection, Target)> {
        let (owner, property) = event
            .item_text_key()?
            .strip_prefix("property:")?
            .split_once(':')?;
        let panel = self.panel.as_ref()?;
        let row = panel
            .projection
            .properties
            .iter()
            .find(|row| row.owner_id() == owner && row.property == property)?;
        let target = Target {
            asset: panel.asset,
            revision: panel.revision,
            owner: owner.into(),
            property: property.into(),
            component: -1,
        };
        Some((row, target))
    }

    /// The reference field a press on an asset row asks to open, and its anchor.
    pub(crate) fn reference_field(
        &self,
        event: &UiActionEvent,
    ) -> Option<(ReferenceField, UiElementId)> {
        if event.authored_id() != "graph-property-asset"
            || !matches!(event.payload(), Some(UiActionPayloadData::Command(_)))
        {
            return None;
        }
        let (row, target) = self.shown_property(event)?;
        let field = ReferenceField {
            kind: "asset".into(),
            filter: row.asset_kind.clone(),
            value: row.value.clone(),
            target: Arc::new(PropertyReference(target)),
        };
        Some((field, event.source()))
    }

    pub(super) fn handle_list(
        &self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let button = event.authored_id().strip_prefix("graph-list-")?;
        if !matches!(event.payload(), Some(UiActionPayloadData::Command(_))) {
            return None;
        }
        let (row, mut target) = self.shown_property(event)?;
        let operation = list_field::operation(button, row.list_index)?;
        if let Some((list, _, _)) = list_element(&target.property) {
            target.property = list.to_owned();
        }
        Some(commit_edit(target, session, move |session, target| {
            commands::edit_list(session, &target.owner, &target.property, operation)
        }))
    }

    /// A press on an asset row's open button: the asset it references, shown in Assets.
    pub(super) fn handle_open(
        &self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if event.authored_id() != "graph-property-open"
            || event.what() != (UiEventId::Command, UiEventPhase::End)
        {
            return None;
        }
        let asset = self.shown_property(event)?.0.value.clone();
        Some(acacia_editor_ui::actions::result(
            session.command(move |session| session.select_asset(&asset))?,
        ))
    }
}
