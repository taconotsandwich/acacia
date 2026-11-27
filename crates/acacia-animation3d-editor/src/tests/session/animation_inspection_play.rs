//! Reading a running game. All the editor has of it is what the backend answers.

#[cfg(feature = "graph")]
use acacia_graph_editor::session::GraphEditing;
use std::path::Path;
use std::sync::{Arc, Mutex};

use acacia_animation3d::inspection::{
    ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimatorBlending,
    AnimatorInspection, AnimatorPoseGraph,
};
use acacia_core::playback::{
    PLAYBACK_HISTORY_PAYLOAD, PLAYBACK_ROWS_PAYLOAD, PlaybackContribution, PlaybackHandle,
    PlaybackHistoryEntry, PlaybackResult, PlaybackRow, SPRITE_PLAYBACK_INSPECTION_DOMAIN,
};
use acacia_graph::NodeId;
use acacia_node::NodeFile;
use uuid::Uuid;

use acacia_editor::play::{
    InspectionIdentity, InspectionRecord, InspectionReply, InspectionRequest, InspectionSnapshot,
    InspectionUnavailable, PlayError, PlayModeBackend, PlaySessionId, PlayStepResult, PlayViewport,
};

use super::*;

#[derive(Debug, Default)]
struct Game {
    running: Option<PlaySessionId>,
    /// What each domain the game was built with answers.
    answers: Vec<(&'static str, Vec<InspectionRecord>)>,
    /// What the running session says instead of answering.
    refuses_with: Option<InspectionUnavailable>,
}

type SharedGame = Arc<Mutex<Game>>;

#[derive(Debug)]
struct RunningGame(SharedGame);

impl PlayModeBackend for RunningGame {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        _world: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.0.lock().unwrap().running = Some(PlaySessionId::fresh());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Ok(PlayStepResult::default())
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.0.lock().unwrap().running = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.0.lock().unwrap().running.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        self.0.lock().unwrap().running
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        let game = self.0.lock().unwrap();
        if let Some(reason) = game.refuses_with.clone() {
            return Err(reason);
        }
        let answer = game
            .answers
            .iter()
            .find(|(domain, _)| *domain == request.domain);
        let Some((_, records)) = answer else {
            return Err(InspectionUnavailable::UnknownDomain {
                domain: request.domain,
            });
        };
        Ok(InspectionSnapshot {
            session: game.running.unwrap(),
            domain: request.domain,
            frame: 12,
            records: records.clone(),
        })
    }
}

struct InspectedPlay {
    project: AnimatedProject,
    game: SharedGame,
    session: PlaySessionId,
    source: AnimationInspectionSource,
}

fn playing() -> InspectedPlay {
    let mut project = AnimatedProject::new();
    let game = SharedGame::default();
    project
        .session
        .new_world(Some("assets/worlds/play.acacia".to_string()));
    project
        .session
        .install_play_backend(RunningGame(Arc::clone(&game)))
        .unwrap();
    assert!(project.session.enter_play_mode().unwrap().is_success());
    let session = project.session.play_inspection_session().unwrap();
    InspectedPlay {
        project,
        game,
        session,
        source: AnimationInspectionSource::Playing(session),
    }
}

fn record(entity: Uuid, payload: Vec<u8>) -> InspectionRecord {
    InspectionRecord {
        identity: InspectionIdentity {
            entity,
            graph_revision: None,
            execution: None,
            source_node: None,
        },
        payload,
    }
}

fn history_record(entries: &[PlaybackHistoryEntry]) -> InspectionRecord {
    record(
        Uuid::nil(),
        acacia_binary::typed_payload::encode(PLAYBACK_HISTORY_PAYLOAD, &entries).unwrap(),
    )
}

fn history_entry(frame: u64, entity: Uuid) -> PlaybackHistoryEntry {
    PlaybackHistoryEntry {
        sequence: frame,
        frame,
        entity,
        event: PlaybackHistoryEvent::TornDown,
    }
}

fn row(asset: AssetId, source_node: Option<u32>) -> PlaybackRow {
    PlaybackRow {
        handle: PlaybackHandle::INVALID,
        owner: PlaybackOwner::NONE,
        asset: Some(asset),
        source_node,
        time: Some(0.5),
        progress: Some(0.5),
        phase: PlaybackPhase::Playing,
        result: PlaybackResult::Active,
        contribution: PlaybackContribution::Active,
    }
}

fn animator(graph: AssetId, revision: u64, rows: Vec<PlaybackRow>) -> AnimatorInspection {
    AnimatorInspection {
        graph,
        graph_revision: Some(revision),
        playbacks: rows,
        blending: AnimatorBlending::default(),
        pose_graph: AnimatorPoseGraph::default(),
    }
}

fn animator_record(entity: Uuid, inspection: &AnimatorInspection) -> InspectionRecord {
    record(
        entity,
        acacia_binary::typed_payload::encode(ANIMATOR_INSPECTION_PAYLOAD, inspection).unwrap(),
    )
}

/// A running node of the document as it stands: the id the compiler gave it.
fn authored_node(project: &AnimatedProject, of: NodeId) -> u32 {
    let compiled = compile_authored_animation_graph(&project.authored.graph);
    let compiled = compiled.ok().unwrap();
    (0..64)
        .find(|node| compiled.source_node(*node) == Some(of))
        .unwrap()
}

#[test]
fn a_reading_of_a_game_gathers_what_both_animation_packages_answer() {
    let playing = playing();
    let InspectedPlay {
        mut project,
        game,
        source,
        ..
    } = playing;
    let walker = Uuid::new_v4();
    let sprite = Uuid::new_v4();
    let inspection = animator(
        project.graph,
        project.revision(),
        vec![row(project.clip, None)],
    );
    let sprite_rows = vec![row(project.clip, None)];
    game.lock().unwrap().answers = vec![
        (
            ANIMATION3D_INSPECTION_DOMAIN,
            vec![
                animator_record(walker, &inspection),
                history_record(&[history_entry(9, walker)]),
            ],
        ),
        (
            SPRITE_PLAYBACK_INSPECTION_DOMAIN,
            vec![
                record(
                    sprite,
                    acacia_binary::typed_payload::encode(PLAYBACK_ROWS_PAYLOAD, &sprite_rows)
                        .unwrap(),
                ),
                history_record(&[history_entry(3, sprite)]),
            ],
        ),
    ];

    assert_eq!(project.session.animation_inspection_source(), Some(source));
    let reading = project.session.inspect_animation(source).unwrap();

    assert_eq!(reading.frame, 12);
    assert_eq!(
        reading.animators,
        [InspectedAnimator {
            entity: walker,
            inspection
        }]
    );
    assert_eq!(
        reading.sprites,
        [InspectedSprite {
            entity: sprite,
            playbacks: sprite_rows.clone()
        }]
    );
    assert_eq!(
        reading
            .history
            .iter()
            .map(|entry| entry.frame)
            .collect::<Vec<_>>(),
        [3, 9],
        "the history of both reads in the order it happened"
    );
    assert_eq!(sprite_rows[0].asset, Some(project.clip));
}

#[test]
fn a_row_of_a_game_leads_to_its_authored_node_while_it_runs_that_revision() {
    let InspectedPlay {
        mut project,
        source,
        ..
    } = playing();
    let node = authored_node(&project, project.authored.jump);
    let reading = InspectedAnimator {
        entity: Uuid::new_v4(),
        inspection: animator(project.graph, project.revision(), Vec::new()),
    };
    let target = reading
        .inspection
        .row_target(&row(project.clip, Some(node)))
        .unwrap();

    assert_eq!(
        target,
        AnimationEntryTarget::Node {
            graph: project.graph,
            revision: project.revision(),
            node
        }
    );
    assert_eq!(
        project.session.navigate_animation_entry(source, target),
        Ok(())
    );
    assert_eq!(
        project.selected_elements(),
        [GraphElementId::Node(project.authored.jump)]
    );
}

#[test]
fn a_node_of_a_revision_the_document_has_left_is_refused() {
    let InspectedPlay {
        mut project,
        source,
        ..
    } = playing();
    let node = authored_node(&project, project.authored.jump);
    let authored = project.revision();
    let ran = authored.wrapping_add(1);

    assert_eq!(
        project.session.navigate_animation_entry(
            source,
            AnimationEntryTarget::Node {
                graph: project.graph,
                revision: ran,
                node,
            }
        ),
        Err(AnimationInspectionError::StaleGraph {
            graph: project.graph,
            inspected: ran,
            authored,
        })
    );
    assert!(project.session.graphs().graph_snapshot().is_none());
}

#[test]
fn a_reading_of_an_earlier_session_is_refused() {
    let InspectedPlay {
        mut project,
        game,
        source,
        ..
    } = playing();
    game.lock().unwrap().answers = vec![(ANIMATION3D_INSPECTION_DOMAIN, Vec::new())];
    assert!(project.session.inspect_animation(source).is_ok());

    assert!(project.session.exit_play_mode().unwrap().is_success());
    assert_eq!(
        project.session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession)
    );

    assert!(project.session.enter_play_mode().unwrap().is_success());
    assert_eq!(
        project.session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession),
        "another run of the same game is another session"
    );
    assert_eq!(
        project
            .session
            .navigate_animation_entry(source, AnimationEntryTarget::Asset(project.clip)),
        Err(AnimationInspectionError::StaleSession)
    );
    let current = project.session.animation_inspection_source().unwrap();
    assert_ne!(current, source);
    assert!(project.session.inspect_animation(current).is_ok());
}

#[test]
fn entering_play_ends_a_preview() {
    let mut project = AnimatedProject::new();
    let (preview, _) = project.running();
    let game = SharedGame::default();
    project
        .session
        .new_world(Some("assets/worlds/play.acacia".to_string()));
    project
        .session
        .install_play_backend(RunningGame(Arc::clone(&game)))
        .unwrap();

    assert!(project.session.enter_play_mode().unwrap().is_success());

    assert_eq!(
        project.session.inspect_animation(preview),
        Err(AnimationInspectionError::StaleSession)
    );
    assert!(project.session.preview_owners().is_empty());
}

#[test]
fn a_preview_waits_for_a_running_game_to_end() {
    let InspectedPlay {
        mut project,
        source,
        ..
    } = playing();

    assert_eq!(
        project.session.open_animator_preview(project.graph),
        Err(AnimationInspectionError::PlayRunning)
    );

    assert_eq!(
        project.session.animation_inspection_source(),
        Some(source),
        "what runs is still what is read"
    );
    assert!(project.session.preview_owners().is_empty());
}

#[test]
fn a_game_with_one_animation_package_still_reads() {
    let InspectedPlay {
        mut project,
        game,
        source,
        ..
    } = playing();
    game.lock().unwrap().answers = vec![(SPRITE_PLAYBACK_INSPECTION_DOMAIN, Vec::new())];

    assert!(project.session.inspect_animation(source).is_ok());
}

#[test]
fn a_game_without_animation_says_so() {
    let InspectedPlay {
        mut project,
        source,
        ..
    } = playing();

    assert!(matches!(
        project.session.inspect_animation(source),
        Err(AnimationInspectionError::Unavailable(
            InspectionUnavailable::UnknownDomain { .. }
        ))
    ));
}

#[test]
fn a_refusal_from_the_game_is_passed_on() {
    let InspectedPlay {
        mut project,
        game,
        session,
        source,
    } = playing();
    let reason = InspectionUnavailable::ProviderFailed {
        domain: ANIMATION3D_INSPECTION_DOMAIN.to_owned(),
        detail: "broken".to_owned(),
    };
    game.lock().unwrap().refuses_with = Some(reason.clone());
    assert_eq!(
        project.session.inspect_animation(source),
        Err(AnimationInspectionError::Unavailable(reason))
    );

    game.lock().unwrap().refuses_with = Some(InspectionUnavailable::StaleSession {
        requested: session,
        answered_by: PlaySessionId::fresh(),
    });
    assert_eq!(
        project.session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession)
    );
}

#[test]
fn a_record_this_editor_cannot_read_is_reported() {
    let InspectedPlay {
        mut project,
        game,
        source,
        ..
    } = playing();
    game.lock().unwrap().answers = vec![(
        ANIMATION3D_INSPECTION_DOMAIN,
        vec![record(Uuid::new_v4(), b"not a reading".to_vec())],
    )];

    assert!(matches!(
        project.session.inspect_animation(source),
        Err(AnimationInspectionError::Decode { domain, .. })
            if domain == ANIMATION3D_INSPECTION_DOMAIN
    ));
}
