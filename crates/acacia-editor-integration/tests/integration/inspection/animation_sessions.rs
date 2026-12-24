//! What a real session says about its animation, from assets it loaded for itself
//! out of a project. The compiled play child is asked what any session can answer.
//! A playback needs a game to start it, and this one has no scripts, so that row is
//! asked of the same backend in process, with a provider standing in for the game.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acacia_animation3d::components::Animator3D;
use acacia_animation3d::graph::eval::{PlayStateOptions, StateTarget};
use acacia_animation3d::inspection::{ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimatorInspection};
use acacia_binary::typed_payload;
use acacia_core::playback::{
    PLAYBACK_HISTORY_PAYLOAD, PLAYBACK_ROWS_PAYLOAD, PlaybackHandle, PlaybackHistoryEntry, PlaybackHistoryEvent,
    PlaybackOwner, PlaybackPhase, PlaybackResult, PlaybackRow, SPRITE_PLAYBACK_INSPECTION_DOMAIN,
};
use acacia_ecs::World;
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::ipc_backend::IpcPlayBackend;
use acacia_editor_play::{PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::{ControlledClock, RuntimePlayBackend};
use acacia_inspection::{
    GraphRevision, InspectionIdentity, InspectionProvider, InspectionRecord, InspectionRequest, InspectionSnapshot,
    PlaySessionId,
};
use acacia_value::Value;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use fixture::{CHANNEL, IDLE_NODE, JUMP_NODE, project};

mod fixture;

const JUMP: StateTarget = StateTarget {
    channel: CHANNEL,
    state: 1,
};
const GAME_DOMAIN: &str = "fixture.game";
const FRAME_DELTA: f32 = 1.0 / 30.0;
/// Long enough to start a process and load a project on a loaded machine.
const LOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// What a game's own code does: starts a playback on an animator.
struct Game {
    walker: Uuid,
    owner: PlaybackOwner,
}

impl InspectionProvider for Game {
    fn domain(&self) -> &str {
        GAME_DOMAIN
    }

    fn capture(
        &self,
        _world: &World,
        _query: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        Ok(Vec::new())
    }

    fn command(
        &self,
        world: &mut World,
        _command: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        use acacia_inspection::InspectionProviderError;
        let entity = world
            .lookup_by_id(self.walker)
            .ok_or_else(|| InspectionProviderError::MissingState("the walker is not in the world".to_owned()))?;
        let mut animator = world
            .get_component_mut::<Animator3D>(entity)
            .ok_or_else(|| InspectionProviderError::MissingState("the walker has no animator".to_owned()))?;
        let handle = acacia_animation3d::engine::animator_play_state(
            &mut animator,
            JUMP,
            PlayStateOptions {
                fade: 0.0,
                owner: self.owner,
                ..PlayStateOptions::default()
            },
        );
        Ok(vec![InspectionRecord {
            identity: InspectionIdentity {
                entity: self.walker,
                graph_revision: None,
                execution: None,
                source_node: None,
            },
            payload: serde_json::to_vec(&handle).unwrap(),
        }])
    }
}

fn asking(session: PlaySessionId, domain: &str) -> InspectionRequest {
    InspectionRequest {
        session,
        domain: domain.to_owned(),
        query: Vec::new(),
    }
}

fn payload_of<T: DeserializeOwned>(snapshot: &InspectionSnapshot, entity: Uuid, payload_type: &str) -> Option<T> {
    let record = snapshot
        .records
        .iter()
        .find(|record| record.identity.entity == entity)?;
    Some(typed_payload::decode(payload_type, &record.payload).unwrap())
}

fn animator_of(snapshot: &InspectionSnapshot, entity: Uuid) -> Option<AnimatorInspection> {
    payload_of(snapshot, entity, ANIMATOR_INSPECTION_PAYLOAD)
}

fn history_of(snapshot: &InspectionSnapshot) -> Vec<PlaybackHistoryEntry> {
    payload_of(snapshot, Uuid::nil(), PLAYBACK_HISTORY_PAYLOAD).expect("every answer carries the history")
}

/// Run the game until what `domain` answers satisfies `done`.
fn run_until(
    backend: &mut impl PlayModeBackend,
    session: PlaySessionId,
    domain: &str,
    done: impl Fn(&InspectionSnapshot) -> bool,
) -> InspectionSnapshot {
    let deadline = Instant::now() + LOAD_TIMEOUT;
    loop {
        backend.step(1).unwrap();
        let snapshot = backend.inspect(asking(session, domain)).unwrap();
        if done(&snapshot) {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "{domain} never answered as expected; its last answer held {} records and history {:?}",
            snapshot.records.len(),
            history_of(&snapshot)
        );
    }
}

/// The staged child, because another step's build can replace the one in `target/debug` mid-run.
fn play_child() -> PathBuf {
    let child = std::env::var_os("ACACIA_PLAY_CHILD_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/acacia-dev/play-child-fixture/debug/acacia-play-child")
        });
    assert!(child.is_file(), "stage the compiled play child at {child:?}");
    child
}

#[test]
fn a_compiled_play_child_says_what_its_animators_are_doing() {
    let project = project();
    let mut child =
        IpcPlayBackend::spawn_with_timeout(&play_child(), LOAD_TIMEOUT).expect("the compiled child must spawn");
    child
        .enter(PlaySessionStart::new(&project.world, project.dir.path()))
        .unwrap();
    let session = child.inspection_session().unwrap();

    let snapshot = run_until(&mut child, session, ANIMATION3D_INSPECTION_DOMAIN, |snapshot| {
        animator_of(snapshot, project.walker).is_some_and(|reading| reading.graph_revision.is_some())
    });

    let record = snapshot
        .records
        .iter()
        .find(|record| record.identity.entity == project.walker)
        .unwrap();
    assert_eq!(
        record.identity.graph_revision,
        Some(GraphRevision {
            graph: project.graph.value(),
            revision: project.revision,
        })
    );
    let reading = animator_of(&snapshot, project.walker).unwrap();
    assert_eq!(reading.graph, project.graph);
    assert_eq!(reading.graph_revision, Some(project.revision));
    assert_eq!(reading.blending.clips.len(), 1, "{reading:?}");
    assert_eq!(reading.blending.clips[0].clip, project.idle);
    assert_eq!(reading.blending.clips[0].weight, 1.0);
    let graph = &reading.pose_graph;
    assert_eq!(graph.channels[0].channel, CHANNEL);
    assert_eq!(graph.channels[0].state_name, "Idle");
    assert!(
        graph.active_nodes.iter().any(|node| node.source_node == IDLE_NODE),
        "{graph:?}"
    );
    assert_eq!(graph.parameters[0].name, "mix");
    assert_eq!(graph.parameters[0].value, Value::from_f32(0.25));
    assert_eq!(history_of(&snapshot), Vec::new());

    let snapshot = run_until(&mut child, session, SPRITE_PLAYBACK_INSPECTION_DOMAIN, |snapshot| {
        payload_of::<Vec<PlaybackRow>>(snapshot, project.sprite, PLAYBACK_ROWS_PAYLOAD)
            .is_some_and(|rows| !rows.is_empty())
    });
    let rows: Vec<PlaybackRow> = payload_of(&snapshot, project.sprite, PLAYBACK_ROWS_PAYLOAD).unwrap();
    assert_eq!(rows[0].asset, Some(project.sprite_clip));
    assert_eq!(rows[0].handle, PlaybackHandle::INVALID);
    assert_eq!(rows[0].phase, PlaybackPhase::Paused);
    let history = history_of(&snapshot);
    assert_eq!(history.len(), 1, "{history:?}");
    assert_eq!(history[0].entity, project.sprite);
    assert_eq!(
        history[0].event,
        PlaybackHistoryEvent::Started {
            handle: PlaybackHandle::INVALID,
            owner: PlaybackOwner::NONE,
            asset: Some(project.sprite_clip),
        }
    );

    child.exit().unwrap();
}

#[test]
fn a_session_lists_a_playback_from_its_start_to_its_end() {
    crate::initialize_editor_registry();
    let project = project();
    let owner = acacia_core::engine::playback_owner_from_raw(9);
    let mut backend = RuntimePlayBackend::new(&["acacia-animation3d", "acacia-animation2d", "acacia-rendering2d"])
        .with_inspection_provider(Game {
            walker: project.walker,
            owner,
        });
    // The clip is a quarter of a second. Time from a clock of frames, not the wall, keeps
    // it playing for the reading below however slow the machine.
    backend
        .set_controlled_clock(ControlledClock {
            frame_delta: FRAME_DELTA,
            fixed_delta: None,
        })
        .unwrap();
    backend
        .enter(PlaySessionStart::new(&project.world, project.dir.path()))
        .unwrap();
    let session = backend.inspection_session().unwrap();
    run_until(&mut backend, session, ANIMATION3D_INSPECTION_DOMAIN, |snapshot| {
        animator_of(snapshot, project.walker).is_some_and(|reading| reading.graph_revision.is_some())
    });

    let started = backend.inspection_command(asking(session, GAME_DOMAIN)).unwrap();
    let handle: PlaybackHandle = serde_json::from_slice(&started.records[0].payload).unwrap();

    let playing = run_until(&mut backend, session, ANIMATION3D_INSPECTION_DOMAIN, |snapshot| {
        let reading = animator_of(snapshot, project.walker).unwrap();
        reading.playbacks.iter().any(|row| row.handle == handle)
    });
    let reading = animator_of(&playing, project.walker).unwrap();
    let row = reading.playbacks.iter().find(|row| row.handle == handle).unwrap();
    assert_eq!(row.owner, owner);
    assert_eq!(row.asset, Some(project.jump));
    assert_eq!(row.source_node, Some(JUMP_NODE));
    assert_eq!(row.phase, PlaybackPhase::Playing);
    assert_eq!(row.result, PlaybackResult::Active);
    assert!(row.time.is_some_and(|time| time < 0.25), "{row:?}");
    assert!(row.progress.is_some_and(|progress| progress < 1.0), "{row:?}");

    let ended = run_until(&mut backend, session, ANIMATION3D_INSPECTION_DOMAIN, |snapshot| {
        history_of(snapshot)
            .iter()
            .any(|entry| matches!(entry.event, PlaybackHistoryEvent::Ended { handle: ended, .. } if ended == handle))
    });
    let reading = animator_of(&ended, project.walker).unwrap();
    let row = reading.playbacks.iter().find(|row| row.handle == handle).unwrap();
    assert_eq!(
        row.phase,
        PlaybackPhase::Holding,
        "a clip played once rests on its last pose"
    );
    assert_eq!(row.result, PlaybackResult::Completed);
    let events: Vec<_> = history_of(&ended).into_iter().map(|entry| entry.event).collect();
    assert!(
        events.contains(&PlaybackHistoryEvent::Started {
            handle,
            owner,
            asset: Some(project.jump),
        }),
        "{events:?}"
    );
    assert!(
        events.contains(&PlaybackHistoryEvent::Ended {
            handle,
            result: PlaybackResult::Completed,
        }),
        "{events:?}"
    );

    backend.exit().unwrap();
}

#[test]
fn a_session_with_nothing_animating_answers_with_no_rows() {
    crate::initialize_editor_registry();
    let mut backend = RuntimePlayBackend::new(&[])
        .with_inspection_provider(acacia_animation3d::inspection::AnimatorInspectionProvider)
        .with_inspection_provider(acacia_animation2d::inspection::SpriteInspectionProvider);
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    backend
        .enter(PlaySessionStart::new(&minimal_world(), project.path()))
        .unwrap();
    let session = backend.inspection_session().unwrap();
    backend.step(2).unwrap();

    for domain in [ANIMATION3D_INSPECTION_DOMAIN, SPRITE_PLAYBACK_INSPECTION_DOMAIN] {
        let snapshot = backend.inspect(asking(session, domain)).unwrap();
        assert_eq!(snapshot.records.len(), 1, "{domain}: only its history");
        assert_eq!(history_of(&snapshot), Vec::new());
    }

    backend.exit().unwrap();
}
