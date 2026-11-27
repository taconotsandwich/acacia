use crate::graph_authoring::GraphEditorSnapshot;
use crate::graph_projection::GraphPropertyProjection;
use crate::session::GraphEditing;
use crate::snapshot::GraphSnapshot;
use acacia_core::AssetId;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{
    UiActionPayloadData, UiElementId, UiEventId, UiEventPhase, UiPropertyId, UiValueData,
};
use acacia_ui_controls::field::{FieldContext, FieldEdit, FieldEvent};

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

#[derive(Clone)]
struct Draft {
    source: UiElementId,
    target: Target,
    bound: String,
    value: String,
    state: FieldEdit,
}

impl Draft {
    fn transition(&mut self, event: FieldEvent) -> acacia_ui_controls::field::FieldEffect {
        self.state.transition(
            event,
            &FieldContext {
                text: &self.value,
                bound: &self.bound,
                target: &self.target.stamp(),
                focused: event != FieldEvent::Blur,
                commit_on_blur: true,
                clear_on_accept: false,
                rejected: false,
            },
        )
    }
}

#[derive(Clone, Default)]
pub(super) struct Editing {
    draft: Option<Draft>,
    replacements: Vec<(UiElementId, String)>,
    clear_focus: Option<u64>,
}

impl Editing {
    pub fn cancel(&mut self) -> bool {
        let Some(draft) = self.draft.take() else {
            return false;
        };
        self.replacements.push((draft.source, draft.bound));
        true
    }

    pub fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        session: &SessionHandle,
        hidden: bool,
    ) -> bool {
        let Some(draft) = &self.draft else {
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
            // A replacement document supplies its own value; never restore the old one over it.
            // The field keeps what was typed while it holds focus, so the
            // discarded draft gives way to the value the document has now.
            let target = &draft.target;
            if let Some(value) = graph
                .and_then(|graph| shown(graph, &target.owner, &target.property, target.component))
            {
                self.replacements.push((draft.source, value));
            }
            self.draft = None;
            return true;
        }
        hidden && self.cancel()
    }

    pub fn preserve(&self, properties: &mut [GraphPropertyProjection]) {
        let Some(draft) = &self.draft else { return };
        let Some(property) = properties.iter_mut().find(|property| {
            property.owner_id() == draft.target.owner && property.property == draft.target.property
        }) else {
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

    pub fn publish(&mut self, commands: &mut UiPresentationCommands) {
        for (element, value) in self.replacements.drain(..) {
            commands.declare_access(element);
            commands.set_text(element, &value);
            commands.release_access(element);
        }
        if let Some(window) = self.clear_focus.take() {
            commands.clear_focus(window);
        }
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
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
        if matches!(
            event.what(),
            (UiEventId::Focus, UiEventPhase::Start) | (UiEventId::Press, UiEventPhase::Start)
        ) || event.changed() == Some(UiPropertyId::TEXT)
        {
            if !self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.source == event.source())
            {
                let state = session.read();
                let snapshot = state.snapshot.graph_panel().graph_editor.as_ref()?;
                let bound = shown(snapshot, owner, property, component)?;
                let mut draft = Draft {
                    source: event.source(),
                    target: Target {
                        asset: snapshot.asset_id,
                        revision: snapshot.revision,
                        owner: owner.into(),
                        property: property.into(),
                        component,
                    },
                    value: bound.clone(),
                    bound,
                    state: FieldEdit::default(),
                };
                draft.transition(FieldEvent::Focus);
                self.draft = Some(draft);
            }
            if event.changed() == Some(UiPropertyId::TEXT) {
                let draft = self.draft.as_mut()?;
                draft.value = event.text()?.into();
                draft.transition(FieldEvent::Edit);
            }
            return Some(Ok(()));
        }
        if !self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.source == event.source())
        {
            return None;
        }
        if event.changed() == Some(UiPropertyId::VALUE)
            && event.authored_id() == "graph-property-toggle"
        {
            let UiActionPayloadData::Value(value) = event.payload()? else {
                return None;
            };
            let UiValueData::Boolean(value) = value.data().ok()? else {
                return None;
            };
            let mut draft = self.draft.take()?;
            draft.value = value.get().to_string();
            return Some(commit(draft, session));
        }
        let transition = match event.what() {
            (UiEventId::Submit, UiEventPhase::End) => FieldEvent::Accept,
            (UiEventId::Focus, UiEventPhase::End) => FieldEvent::Blur,
            (UiEventId::Submit, UiEventPhase::Cancel) => FieldEvent::Cancel,
            (UiEventId::Mount, UiEventPhase::End) => {
                self.draft = None;
                return Some(Ok(()));
            }
            _ => return None,
        };
        let mut draft = self.draft.take()?;
        let dirty = draft.state.dirty;
        let effect = draft.transition(transition);
        if let Some(value) = effect.replacement {
            self.replacements.push((draft.source, value));
        }
        if transition == FieldEvent::Cancel {
            self.clear_focus = Some(event.window());
        }
        if !effect.commit || !dirty {
            return Some(Ok(()));
        }
        let source = draft.source;
        let bound = draft.bound.clone();
        let result = commit(draft, session);
        if result.is_err() {
            self.replacements.push((source, bound));
        }
        Some(result)
    }
}

/// The text a property's field shows for `component` in `snapshot`.
fn shown(
    snapshot: &GraphEditorSnapshot,
    owner: &str,
    property: &str,
    component: i32,
) -> Option<String> {
    let projection = crate::graph_surface::project_graph_snapshot(snapshot).ok()?;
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

fn commit(draft: Draft, session: &SessionHandle) -> Result<(), String> {
    commit_value(draft.target, draft.value, session)
}

pub(super) fn commit_value(
    target: Target,
    value: String,
    session: &SessionHandle,
) -> Result<(), String> {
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
) -> Result<(), String> {
    session
        .with_services(move |services| {
            let mut session = services.session().borrow_mut();
            if !session
                .graphs()
                .graph_snapshot()
                .is_some_and(|snapshot| target.current(&snapshot))
            {
                return Err("The graph changed; the property edit was discarded.".into());
            }
            let result = edit(&mut session, &target);
            services
                .render()
                .refresh_editor(&mut session, &result.refresh_hints);
            acacia_editor_ui::actions::result(result)
        })
        .unwrap_or_else(|| Err("Graph services are unavailable".into()))
}
