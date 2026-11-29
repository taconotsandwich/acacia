use super::*;
use acacia_editor::session::{PreviewHooks, PreviewPrompt, PreviewSubject};
use acacia_editor::state::EditorState;
use std::path::PathBuf;

fn dirty_session() -> EditorSession {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.create_node();
    let session = EditorSession::from_state(state);
    assert!(session.snapshot().is_world_dirty);
    session
}

#[test]
fn save_failure_cannot_continue_any_destructive_intent() {
    for intent in [
        DocumentIntent::New(NodeDimension::General),
        DocumentIntent::Open,
        DocumentIntent::Close,
        DocumentIntent::Quit,
    ] {
        let mut session = dirty_session();
        let mut workflow = DocumentWorkflow::default();
        assert_eq!(
            workflow.begin(&mut session, intent).request,
            DocumentRequest::SaveChanges(intent)
        );
        let update = workflow.decide(&mut session, SaveDecision::Save);
        assert_eq!(update.request, DocumentRequest::None);
        assert_eq!(update.commands.len(), 1);
        assert_eq!(update.commands[0].status, EditorCommandStatus::Failed);
        assert_eq!(
            session.world_document_path(),
            Some("assets/worlds/main.acacia")
        );
        assert!(session.snapshot().is_world_dirty);
        assert!(
            workflow
                .decide(&mut session, SaveDecision::Discard)
                .commands
                .is_empty()
        );
    }
}

#[test]
fn cancelling_preserves_document_and_discard_executes_only_the_pending_action() {
    let mut session = dirty_session();
    let mut workflow = DocumentWorkflow::default();
    workflow.begin(&mut session, DocumentIntent::Close);
    // A second window cannot change Close into Quit while the question is open.
    assert_eq!(
        workflow.begin(&mut session, DocumentIntent::Quit).request,
        DocumentRequest::None
    );
    workflow.decide(&mut session, SaveDecision::Cancel);
    assert!(session.world_document_path().is_some());
    workflow.begin(&mut session, DocumentIntent::Close);
    let closed = workflow.decide(&mut session, SaveDecision::Discard);
    assert_eq!(closed.request, DocumentRequest::None);
    assert_eq!(closed.commands.len(), 1);
    assert!(session.world_document_path().is_none());
    assert!(
        workflow
            .decide(&mut session, SaveDecision::Discard)
            .commands
            .is_empty()
    );
}

#[test]
fn open_picker_cancellation_consumes_the_request_without_changing_document() {
    let mut session = dirty_session();
    let mut workflow = DocumentWorkflow::default();
    workflow.begin(&mut session, DocumentIntent::Open);
    assert_eq!(
        workflow.decide(&mut session, SaveDecision::Discard).request,
        DocumentRequest::ChooseWorld
    );
    assert_eq!(
        workflow.begin(&mut session, DocumentIntent::Quit).request,
        DocumentRequest::None
    );
    workflow.choose_world(&mut session, None);
    assert_eq!(
        session.world_document_path(),
        Some("assets/worlds/main.acacia")
    );
    assert_eq!(
        workflow.begin(&mut session, DocumentIntent::Quit).request,
        DocumentRequest::SaveChanges(DocumentIntent::Quit)
    );
}

#[test]
fn world_open_argument_rebases_a_pick_inside_the_project() {
    let root = PathBuf::from("/projects/world-game");
    let picked = root.join("assets/worlds/level1.acacia");
    assert_eq!(
        world_open_argument(&root, &picked),
        Ok("assets/worlds/level1.acacia".to_string())
    );
}

#[test]
fn world_open_argument_rejects_a_pick_outside_the_project() {
    let root = PathBuf::from("/projects/world-game");
    let picked = Path::new("/elsewhere/level1.acacia");
    let err = world_open_argument(&root, picked).unwrap_err();
    assert!(err.contains("outside the project"), "message: {err}");
}

#[test]
fn saving_persists_the_world_before_close_and_clean_quit_needs_no_prompt() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    let project = temp.path().join("workflow");
    acacia_project::scaffold::create_project(
        &project,
        "workflow",
        acacia_project::scaffold::ScaffoldOptions {
            template_id: "sample-core".into(),
            ..Default::default()
        },
    )
    .unwrap();
    state.set_project("workflow", project.display().to_string(), "ready");
    state.new_world("assets/worlds/main.acacia");
    state.create_node();
    let mut session = EditorSession::from_state(state);
    let mut workflow = DocumentWorkflow::default();
    workflow.begin(&mut session, DocumentIntent::Close);
    let update = workflow.decide(&mut session, SaveDecision::Save);
    assert_eq!(update.commands.len(), 2, "{:?}", update.commands);
    assert!(
        update
            .commands
            .iter()
            .all(|command| command.status == EditorCommandStatus::Succeeded)
    );
    assert!(project.join("assets/worlds/main.acacia").is_file());
    assert!(session.world_document_path().is_none());
    assert_eq!(
        workflow.begin(&mut session, DocumentIntent::Quit).request,
        DocumentRequest::Quit
    );
}

const DRAFT_PROMPT: PreviewPrompt = PreviewPrompt {
    title: "Unapplied Draft",
    description: "Apply the draft?",
};

/// A small domain's preview, holding a draft until it is applied.
#[derive(Debug)]
struct DraftPreview {
    dirty: bool,
    apply_fails: bool,
}

impl PreviewHooks for DraftPreview {
    fn unsaved(&self) -> Option<PreviewPrompt> {
        self.dirty.then_some(DRAFT_PROMPT)
    }

    fn apply(&mut self, _session: &mut EditorSession) -> EditorCommandResult {
        if self.apply_fails {
            return EditorCommandResult::failed(
                "Apply failed.",
                "test",
                EditorCommandErrorKind::State,
                Vec::new(),
            );
        }
        self.dirty = false;
        EditorCommandResult::succeeded("Applied.", "test", Vec::new())
    }
}

fn open_draft(session: &mut EditorSession, apply_fails: bool) -> UnsavedPreview {
    let draft = DraftPreview {
        dirty: true,
        apply_fails,
    };
    let owner = session.open_preview("test.draft", PreviewSubject::World, Box::new(draft));
    UnsavedPreview {
        owner,
        prompt: DRAFT_PROMPT,
    }
}

#[test]
fn unsaved_preview_is_asked_about_first_and_cancel_changes_nothing() {
    let mut session = dirty_session();
    let unsaved = open_draft(&mut session, false);
    let mut workflow = DocumentWorkflow::default();

    assert_eq!(
        workflow.begin(&mut session, DocumentIntent::Close).request,
        DocumentRequest::ApplyPreview(unsaved)
    );
    assert_eq!(
        workflow.begin(&mut session, DocumentIntent::Quit).request,
        DocumentRequest::None,
        "a second window cannot replace an unanswered prompt"
    );

    let cancelled = workflow.decide(&mut session, SaveDecision::Cancel);

    assert_eq!(cancelled.request, DocumentRequest::None);
    assert!(cancelled.commands.is_empty());
    assert_eq!(session.unsaved_preview(), Some(unsaved));
    assert!(session.snapshot().is_world_dirty);
}

#[test]
fn failed_preview_apply_stops_the_intent() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::default();
    let unsaved = open_draft(&mut session, true);
    let mut workflow = DocumentWorkflow::default();
    workflow.begin(&mut session, DocumentIntent::Quit);

    let update = workflow.decide(&mut session, SaveDecision::Save);

    assert_eq!(update.request, DocumentRequest::None);
    assert_eq!(update.commands.len(), 1);
    assert_eq!(update.commands[0].status, EditorCommandStatus::Failed);
    assert_eq!(session.unsaved_preview(), Some(unsaved));
}

#[test]
fn applied_preview_stays_open_and_hands_over_to_the_worlds_own_prompt() {
    let mut session = dirty_session();
    open_draft(&mut session, false);
    let mut workflow = DocumentWorkflow::default();
    workflow.begin(&mut session, DocumentIntent::Close);

    let update = workflow.decide(&mut session, SaveDecision::Save);

    assert_eq!(
        update.request,
        DocumentRequest::SaveChanges(DocumentIntent::Close)
    );
    assert_eq!(update.commands.len(), 1);
    assert_eq!(update.commands[0].status, EditorCommandStatus::Succeeded);
    assert_eq!(session.preview_owners().len(), 1);
    assert_eq!(session.unsaved_preview(), None);
}

#[test]
fn discarded_preview_closes_and_each_unsaved_preview_gets_its_own_answer() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::default();
    let first = open_draft(&mut session, false);
    let second = open_draft(&mut session, false);
    let mut workflow = DocumentWorkflow::default();
    assert_eq!(
        workflow.begin(&mut session, DocumentIntent::Quit).request,
        DocumentRequest::ApplyPreview(first)
    );

    let update = workflow.decide(&mut session, SaveDecision::Discard);
    assert_eq!(update.request, DocumentRequest::ApplyPreview(second));
    assert_eq!(update.commands[0].status, EditorCommandStatus::Succeeded);

    let update = workflow.decide(&mut session, SaveDecision::Discard);
    assert_eq!(update.request, DocumentRequest::Quit);
    assert!(session.preview_owners().is_empty());
}
