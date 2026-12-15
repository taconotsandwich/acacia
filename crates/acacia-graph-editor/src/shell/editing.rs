use crate::graph_authoring::GraphEditorSnapshot;
use crate::graph_projection::GraphPropertyProjection;
use crate::session::GraphEditing;
use crate::snapshot::GraphSnapshot;
use acacia_core::AssetId;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::shell_field::{ShellFieldDraft, ShellFieldOutcome, ShellFieldSession};
use acacia_ui_api::{UIActionPayloadData, UIEventId, UIEventPhase, UIPropertyId, UIValueData};
use acacia_ui_controls::field::FieldEvent;
use acacia_ui_script::{UIActionEvent, UIPresentationCommands, UIPresentationSnapshot};

#[derive(Clone)]
pub(super) struct Target {
    pub asset: AssetId,
    pub revision: u64,
    pub owner: String,
    pub property: String,
    pub component: i32,
}

impl Target {
    pub fn current(&self, snapshot: &GraphEditorSnapshot) -> bool {
        self.asset == snapshot.asset_id && self.revision == snapshot.revision
    }

    pub fn stamp(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}",
            self.asset, self.revision, self.owner, self.property, self.component
        )
    }
}

#[derive(Clone, Default)]
pub(super) struct Editing {
    fields: ShellFieldSession<Target>,
}

impl Editing {
    pub fn cancel(&mut self) -> bool {
        self.fields.cancel_to_bound()
    }

    pub fn observe(&mut self, snapshot: &UIPresentationSnapshot, session: &SessionHandle, hidden: bool) -> bool {
        let Some(draft) = &self.fields.draft else {
            return false;
        };
        let state = session.read();
        let graph = state.snapshot.graph_panel().graph_editor.as_ref();
        let current = graph.is_some_and(|graph| draft.target.current(graph));
        if !current
            || snapshot
                .element(draft.source)
                .is_some_and(|element| !element.visible.get())
        {
            let target = &draft.target;
            if let Some(value) = graph.and_then(|graph| shown(graph, &target.owner, &target.property, target.component))
            {
                self.fields.replacements.push((draft.source, value));
            }
            self.fields.draft = None;
            return true;
        }
        hidden && self.cancel()
    }

    pub fn preserve(&self, properties: &mut [GraphPropertyProjection]) {
        let Some(draft) = &self.fields.draft else { return };
        let Some(property) = properties
            .iter_mut()
            .find(|property| property.owner_id() == draft.target.owner && property.property == draft.target.property)
        else {
            return;
        };
        let value = match draft.target.component {
            0 => &mut property.value_x,
            1 => &mut property.value_y,
            2 => &mut property.value_z,
            3 => &mut property.value_w,
            _ => &mut property.value,
        };
        *value = draft.value.clone();
    }

    pub fn publish(&mut self, commands: &mut UIPresentationCommands) {
        self.fields.publish(commands);
    }

    pub fn handle(
        &mut self,
        event: &UIActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        let component = match event.authored_id() {
            "graph-property-value" | "graph-property-toggle" => -1,
            "graph-property-0" => 0,
            "graph-property-1" => 1,
            "graph-property-2" => 2,
            "graph-property-3" => 3,
            _ => return None,
        };
        let key = event.item_text_key()?.strip_prefix("property:")?;
        let (owner, property) = key.split_once(':')?;
        let is_text_input =
            event.what() == (UIEventId::Input, UIEventPhase::End) && event.subject() == UIPropertyId::TEXT.value();
        if matches!(
            event.what(),
            (UIEventId::Focus, UIEventPhase::Start) | (UIEventId::Press, UIEventPhase::Start)
        ) || is_text_input
        {
            if !self
                .fields
                .draft
                .as_ref()
                .is_some_and(|draft| draft.source == event.source())
            {
                let state = session.read();
                let snapshot = state.snapshot.graph_panel().graph_editor.as_ref()?;
                let bound = shown(snapshot, owner, property, component)?;
                let target = Target {
                    asset: snapshot.asset_id,
                    revision: snapshot.revision,
                    owner: owner.into(),
                    property: property.into(),
                    component,
                };
                let stamp = target.stamp();
                let mut draft = ShellFieldDraft::new(event.source(), target, bound.clone(), bound);
                draft.transition(&stamp, true, FieldEvent::Focus);
                self.fields.draft = Some(draft);
            }
            if is_text_input {
                let draft = self.fields.draft.as_mut()?;
                let stamp = draft.target.stamp();
                draft.value = event.text()?.into();
                draft.transition(&stamp, true, FieldEvent::Edit);
            }
            return Some(Ok(()));
        }
        if !self
            .fields
            .draft
            .as_ref()
            .is_some_and(|draft| draft.source == event.source())
        {
            return None;
        }
        if event.changed() == Some(UIPropertyId::VALUE) && event.authored_id() == "graph-property-toggle" {
            let UIActionPayloadData::Value(value) = event.payload()? else {
                return None;
            };
            let UIValueData::Boolean(value) = value.data().ok()? else {
                return None;
            };
            let mut draft = self.fields.draft.take()?;
            draft.value = value.get().to_string();
            return Some(commit(draft.target, draft.value, session));
        }
        let draft = match self.fields.finish_event(event, Target::stamp)? {
            ShellFieldOutcome::Handled => return Some(Ok(())),
            ShellFieldOutcome::Commit(draft) => draft,
        };
        let source = draft.source;
        let bound = draft.bound;
        let result = commit(draft.target, draft.value, session);
        if result.is_err() {
            self.fields.replacements.push((source, bound));
        }
        Some(result)
    }
}

/// The text a property's field shows for `component` in `snapshot`.
fn shown(snapshot: &GraphEditorSnapshot, owner: &str, property: &str, component: i32) -> Option<String> {
    let projection = crate::graph_surface::project_graph_snapshot(snapshot);
    let row = projection
        .properties
        .into_iter()
        .find(|row| row.owner_id() == owner && row.property == property)?;
    Some(match component {
        0 => row.value_x,
        1 => row.value_y,
        2 => row.value_z,
        3 => row.value_w,
        _ => row.value,
    })
}

fn commit(
    target: Target,
    value: String,
    session: &SessionHandle,
) -> Result<(), acacia_editor_ui::actions::ShellActionError> {
    commit_value(target, value, session)
}

pub(super) fn commit_value(
    target: Target,
    value: String,
    session: &SessionHandle,
) -> Result<(), acacia_editor_ui::actions::ShellActionError> {
    commit_edit(target, session, move |session, target| {
        crate::graph_surface::commands::commit_property(
            session,
            &target.owner,
            &target.property,
            target.component,
            &value,
        )
    })
}

/// Runs `edit` unless the graph moved on from the revision `target` was shown at.
pub(super) fn commit_edit(
    target: Target,
    session: &SessionHandle,
    edit: impl FnOnce(&mut EditorSession, &Target) -> EditorCommandResult + Send + 'static,
) -> Result<(), acacia_editor_ui::actions::ShellActionError> {
    use acacia_editor_ui::actions::ShellActionError;
    session
        .with_services(move |services| {
            let mut session = services.session().borrow_mut();
            if !session
                .graphs()
                .graph_snapshot()
                .is_some_and(|snapshot| target.current(&snapshot))
            {
                return Err(ShellActionError::refused(
                    "The graph changed; the property edit was discarded.",
                ));
            }
            let result = edit(&mut session, &target);
            services.render().refresh_editor(&mut session, &result.refresh_hints);
            acacia_editor_ui::actions::result(result)
        })
        .unwrap_or_else(|| Err(ShellActionError::refused("Graph services are unavailable")))
}
