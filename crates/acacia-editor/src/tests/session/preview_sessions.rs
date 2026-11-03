use std::sync::{Arc, Mutex};

use acacia_core::AssetId;

use crate::state::EditorPanelSnapshot;

use super::*;

#[path = "preview_session_assets.rs"]
mod assets;

#[path = "preview_session_play.rs"]
pub(super) mod play;

const PROMPT: PreviewPrompt = PreviewPrompt {
    title: "Unapplied Fixture",
    description: "Apply the fixture draft?",
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Heard {
    Event(PreviewEvent),
    TornDown(Option<PreviewEvent>),
}

type HeardLog = Arc<Mutex<Vec<Heard>>>;

/// A small domain's preview, which writes down what the session told it.
#[derive(Debug, Default)]
struct FixturePreview {
    heard: HeardLog,
    keep: Vec<PreviewEvent>,
    unsaved: Option<PreviewPrompt>,
    on_tear_down: Option<fn(&mut EditorSession)>,
    closes: Option<PreviewOwnerId>,
    panel_marker: Option<&'static str>,
}

impl FixturePreview {
    fn keeping(keep: &[PreviewEvent]) -> Self {
        Self {
            keep: keep.to_vec(),
            ..Self::default()
        }
    }
}

impl PreviewHooks for FixturePreview {
    fn on_event(
        &mut self,
        event: PreviewEvent,
        _session: &mut EditorSession,
    ) -> PreviewDisposition {
        self.heard.lock().unwrap().push(Heard::Event(event));
        if self.keep.contains(&event) {
            PreviewDisposition::Keep
        } else {
            PreviewDisposition::TearDown
        }
    }

    fn tear_down(&mut self, cause: Option<PreviewEvent>, session: &mut EditorSession) {
        self.heard.lock().unwrap().push(Heard::TornDown(cause));
        if let Some(other) = self.closes {
            session.close_preview(other);
        }
        if let Some(action) = self.on_tear_down {
            action(session);
        }
    }

    fn unsaved(&self) -> Option<PreviewPrompt> {
        self.unsaved
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        if let Some(marker) = self.panel_marker {
            snapshot.selected_asset_id = marker.to_string();
        }
    }
}

/// A preview that takes every default.
#[derive(Debug)]
struct DefaultPreview;

impl PreviewHooks for DefaultPreview {}

fn open(
    session: &mut EditorSession,
    subject: PreviewSubject,
    preview: FixturePreview,
) -> (PreviewOwnerId, HeardLog) {
    let heard = Arc::clone(&preview.heard);
    let id = session.open_preview("test.fixture", subject, Box::new(preview));
    (id, heard)
}

fn heard(log: &HeardLog) -> Vec<Heard> {
    log.lock().unwrap().clone()
}

fn torn_down_by(event: PreviewEvent) -> Vec<Heard> {
    vec![Heard::Event(event), Heard::TornDown(Some(event))]
}

#[test]
fn every_preview_has_an_identifiable_owner_and_ids_are_never_reused() {
    let mut session = EditorSession::default();
    let asset_id = AssetId::new();

    let (world, _) = open(&mut session, PreviewSubject::World, Default::default());
    let (asset, _) = open(
        &mut session,
        PreviewSubject::Asset(asset_id),
        Default::default(),
    );

    assert_ne!(world, asset);
    assert_eq!(
        session.preview_owners(),
        vec![
            PreviewOwner {
                id: world,
                domain: "test.fixture",
                subject: PreviewSubject::World,
            },
            PreviewOwner {
                id: asset,
                domain: "test.fixture",
                subject: PreviewSubject::Asset(asset_id),
            },
        ]
    );

    session.close_preview(asset);
    let (next, _) = open(&mut session, PreviewSubject::World, Default::default());
    assert!(next > asset);
    assert_eq!(
        session.close_preview(asset).status,
        EditorCommandStatus::NoOp,
        "a closed id must not name the preview opened after it"
    );
}

#[test]
fn a_domain_finds_its_preview_by_type() {
    let mut session = EditorSession::default();
    assert!(session.preview::<FixturePreview>().is_none());

    let (other, _) = open(&mut session, PreviewSubject::World, Default::default());
    assert!(session.preview::<DefaultPreview>().is_none());
    let id = session.open_preview(
        "test.default",
        PreviewSubject::World,
        Box::new(DefaultPreview),
    );

    assert_eq!(session.preview::<DefaultPreview>().unwrap().0, id);
    let (found, preview) = session.preview_mut::<FixturePreview>().unwrap();
    assert_eq!(found, other);
    preview.panel_marker = Some("changed");
    assert_eq!(session.snapshot().selected_asset_id, "changed");
}

#[test]
fn a_preview_projects_into_snapshots_only_while_it_is_open() {
    let mut session = EditorSession::default();
    let preview = FixturePreview {
        panel_marker: Some("fixture panel"),
        ..Default::default()
    };
    let (id, _) = open(&mut session, PreviewSubject::World, preview);
    assert_eq!(session.snapshot().selected_asset_id, "fixture panel");

    session.close_preview(id);
    assert_eq!(session.snapshot().selected_asset_id, "");
}

#[test]
fn closing_the_world_document_tears_down_world_previews_only() {
    let mut session = EditorSession::default();
    session.new_world(Some("assets/worlds/main.acacia".to_string()));
    let (_, on_world) = open(&mut session, PreviewSubject::World, Default::default());
    let (_, on_asset) = open(
        &mut session,
        PreviewSubject::Asset(AssetId::new()),
        Default::default(),
    );

    let closed = session.close_world_document();

    assert_eq!(closed.status, EditorCommandStatus::Succeeded);
    assert_eq!(heard(&on_world), torn_down_by(PreviewEvent::DocumentClosed));
    assert!(heard(&on_asset).is_empty());
    assert_eq!(session.preview_owners().len(), 1);
}

#[test]
fn replacing_the_world_document_closes_it_for_previews_and_a_failed_open_does_not() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let path = "assets/worlds/first.acacia";
    session.new_world(Some(path.to_string()));
    assert_eq!(session.save_world().status, EditorCommandStatus::Succeeded);

    let (_, opened) = open(&mut session, PreviewSubject::World, Default::default());
    let failed = session.open_world("assets/worlds/missing.acacia");
    assert_eq!(failed.status, EditorCommandStatus::Failed);
    assert!(heard(&opened).is_empty());
    let reopened = session.open_world(path);
    assert_eq!(reopened.status, EditorCommandStatus::Succeeded);
    assert_eq!(heard(&opened), torn_down_by(PreviewEvent::DocumentClosed));

    let (_, created) = open(&mut session, PreviewSubject::World, Default::default());
    session.new_world(None);
    assert_eq!(heard(&created), torn_down_by(PreviewEvent::DocumentClosed));
}

#[test]
fn a_project_switch_tears_down_every_preview_without_asking() {
    let temp = tempfile::tempdir().unwrap();
    let first_root = temp.path().join("first");
    let second_root = temp.path().join("second");
    let (mut session, _) = EditorSession::create_project(&first_root, None).unwrap();
    EditorSession::create_project(&second_root, None).unwrap();
    let (_, on_world) = open(
        &mut session,
        PreviewSubject::World,
        FixturePreview::keeping(&[PreviewEvent::ProjectSwitched]),
    );
    let (_, on_asset) = open(
        &mut session,
        PreviewSubject::Asset(AssetId::new()),
        Default::default(),
    );

    session.replace_project(&second_root).unwrap();

    let torn_down = vec![Heard::TornDown(Some(PreviewEvent::ProjectSwitched))];
    assert_eq!(heard(&on_world), torn_down);
    assert_eq!(heard(&on_asset), torn_down);
    assert!(session.preview_owners().is_empty());
}

#[test]
fn unsaved_preview_work_refuses_a_project_switch_until_it_is_settled() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let first_root = root.join("first");
    let second_root = root.join("second");
    let (mut session, _) = EditorSession::create_project(&first_root, None).unwrap();
    EditorSession::create_project(&second_root, None).unwrap();
    let preview = FixturePreview {
        unsaved: Some(PROMPT),
        ..Default::default()
    };
    let (id, log) = open(&mut session, PreviewSubject::World, preview);
    assert_eq!(
        session.unsaved_preview(),
        Some(UnsavedPreview {
            owner: id,
            prompt: PROMPT,
        })
    );

    let refused = session.replace_project(&second_root).unwrap_err();

    assert!(matches!(
        refused,
        ProjectReplacementError::UnsavedPreview {
            title: "Unapplied Fixture"
        }
    ));
    assert_eq!(session.project_path(), first_root.to_string_lossy());
    assert!(heard(&log).is_empty());

    session.close_preview(id);
    session.replace_project(&second_root).unwrap();
    assert_eq!(session.project_path(), second_root.to_string_lossy());
}

#[test]
fn a_preview_another_teardown_closed_is_skipped_by_the_event_in_progress() {
    let mut session = EditorSession::default();
    session.new_world(Some("assets/worlds/main.acacia".to_string()));
    let (_, older) = open(&mut session, PreviewSubject::World, Default::default());
    let (newer_id, newer) = open(&mut session, PreviewSubject::World, Default::default());
    session.preview_mut::<FixturePreview>().unwrap().1.closes = Some(newer_id);

    session.close_world_document();

    assert_eq!(heard(&older), torn_down_by(PreviewEvent::DocumentClosed));
    assert_eq!(heard(&newer), vec![Heard::TornDown(None)]);
}

#[test]
fn an_explicit_close_and_an_event_end_a_preview_once_in_either_order() {
    let mut session = EditorSession::default();
    session.new_world(Some("assets/worlds/main.acacia".to_string()));
    let (closed_first, log) = open(&mut session, PreviewSubject::World, Default::default());

    assert_eq!(
        session.close_preview(closed_first).status,
        EditorCommandStatus::Succeeded
    );
    session.close_world_document();
    assert_eq!(heard(&log), vec![Heard::TornDown(None)]);

    session.new_world(Some("assets/worlds/main.acacia".to_string()));
    let (event_first, log) = open(&mut session, PreviewSubject::World, Default::default());
    session.close_world_document();
    assert_eq!(
        session.close_preview(event_first).status,
        EditorCommandStatus::NoOp
    );
    assert_eq!(heard(&log), torn_down_by(PreviewEvent::DocumentClosed));
}
