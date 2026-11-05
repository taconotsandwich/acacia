use acacia_editor::{
    session::{EditorCommandResult, EditorRefreshHint},
    state::{NewNodeParent, NodeDimension},
};

use crate::ScenarioScope;

use super::{
    EditorAction,
    fixture::{CAMERA_ID, DISABLED_ROOT_ID, WORLD_ROOT_ID},
    projection::{
        SessionProjection, capture_session, created_projection, disabled_projection,
        enabled_projection, initial_projection, qualify_canonical_generated_node_id,
        qualify_plain_success, qualify_project_root, renamed_projection, selected_projection,
    },
};

const WORLD_EDIT_HINTS: &[EditorRefreshHint] = &[
    EditorRefreshHint::World,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

#[derive(Debug)]
pub(super) struct AuthoringState {
    action: EditorAction,
    setup: Vec<String>,
    initial: Result<SessionProjection, String>,
    result: Option<AuthoringResult>,
}

#[derive(Debug)]
struct AuthoringResult {
    command: EditorCommandResult,
    created_id: Option<String>,
    projection: Result<SessionProjection, String>,
    root_ids: Vec<String>,
}

impl AuthoringState {
    pub(super) fn prepare(scope: &ScenarioScope, action: EditorAction) -> Result<Self, String> {
        let adapter = scope.editor_session()?;
        adapter.validate_import_worker()?;
        let root = adapter.installation().filesystem_root().to_owned();
        let session = adapter.session()?;
        let setup = qualify_project_root(&session, &root)
            .err()
            .into_iter()
            .collect();
        let initial = capture_session(&session);
        Ok(Self {
            action,
            setup,
            initial,
            result: None,
        })
    }

    pub(super) const fn action(&self) -> EditorAction {
        self.action
    }

    pub(super) fn execute(&mut self, scope: &ScenarioScope) -> Result<(), String> {
        if self.result.is_some() {
            return Err("reviewed editor authoring When executed more than once".to_owned());
        }
        let adapter = scope.editor_session()?;
        let mut session = adapter.session_mut()?;
        let (command, created_id) = match self.action {
            EditorAction::CreateTopLevelNode => {
                let (command, created_id) = session.create_node_with_options(
                    Some("Gameplay Root"),
                    NewNodeParent::TopLevel,
                    None,
                    NodeDimension::D3,
                );
                (command, created_id)
            }
            EditorAction::SelectCamera => (session.select_node(CAMERA_ID), None),
            EditorAction::RenameCamera => (session.rename_node(CAMERA_ID, "Gameplay Camera"), None),
            EditorAction::DisableCamera => (session.set_node_active(CAMERA_ID, false), None),
            EditorAction::EnableDisabledRoot => {
                (session.set_node_active(DISABLED_ROOT_ID, true), None)
            }
        };
        let projection = capture_session(&session);
        let root_ids = session
            .snapshot()
            .nodes
            .iter()
            .filter(|node| node.parent_id.is_none())
            .map(|node| node.id.clone())
            .collect();
        self.result = Some(AuthoringResult {
            command,
            created_id,
            projection,
            root_ids,
        });
        Ok(())
    }

    pub(super) fn qualify(&self) -> Result<(), String> {
        if !self.setup.is_empty() {
            return Err(self.setup.join("; "));
        }
        match &self.initial {
            Ok(initial) if *initial == initial_projection() => {}
            Ok(initial) => {
                return Err(format!(
                    "initial editor projection differs from review: {initial:?}"
                ));
            }
            Err(error) => return Err(error.clone()),
        }
        let result = self
            .result
            .as_ref()
            .ok_or_else(|| "reviewed editor authoring Then ran before When".to_owned())?;
        let (source, hints) = match self.action {
            EditorAction::SelectCamera => (
                "editor",
                &[
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ][..],
            ),
            EditorAction::RenameCamera => ("inspector", WORLD_EDIT_HINTS),
            EditorAction::CreateTopLevelNode
            | EditorAction::DisableCamera
            | EditorAction::EnableDisabledRoot => ("world nodes", WORLD_EDIT_HINTS),
        };
        qualify_plain_success(&result.command, source, hints)?;
        let observed = result.projection.as_ref().map_err(Clone::clone)?;
        let expected = match self.action {
            EditorAction::CreateTopLevelNode => {
                let created_id = result
                    .created_id
                    .as_deref()
                    .ok_or_else(|| "successful create returned no node identity".to_owned())?;
                qualify_canonical_generated_node_id(created_id)?;
                let expected_roots = [
                    WORLD_ROOT_ID.to_owned(),
                    DISABLED_ROOT_ID.to_owned(),
                    created_id.to_owned(),
                ];
                if result.root_ids != expected_roots {
                    return Err(format!(
                        "created top-level root order {:?} differs from {:?}",
                        result.root_ids, expected_roots
                    ));
                }
                created_projection(created_id)
            }
            EditorAction::SelectCamera => selected_projection(),
            EditorAction::RenameCamera => renamed_projection("Gameplay Camera"),
            EditorAction::DisableCamera => disabled_projection(),
            EditorAction::EnableDisabledRoot => enabled_projection(),
        };
        if *observed == expected {
            Ok(())
        } else {
            Err(format!(
                "editor action {:?} produced projection {observed:?}, expected {expected:?}",
                self.action
            ))
        }
    }
}
