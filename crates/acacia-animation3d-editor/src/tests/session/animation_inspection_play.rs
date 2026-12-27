//! Reading a running game. All the editor has of it is what the backend answers.

#[cfg(feature = "graph")]
use acacia_graph_editor::session::GraphEditing;
use std::sync::{Arc, Mutex};

use acacia_animation_core::engine::SPRITE_PLAYBACK_INSPECTION_DOMAIN;
use acacia_animation3d::inspection::{
    ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimatorBlending, AnimatorInspection, AnimatorPoseGraph,
};
use acacia_core::playback::{
    PLAYBACK_HISTORY_PAYLOAD, PLAYBACK_ROWS_PAYLOAD, PlaybackContribution, PlaybackHandle, PlaybackHistoryEntry,
    PlaybackResult, PlaybackRow,
};
use acacia_graph::NodeId;
use acacia_node::NodeFile;
use uuid::Uuid;

use acacia_editor::play::{PlayError, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport};
use acacia_inspection::{
    InspectionIdentity, InspectionRecord, InspectionReply, InspectionRequest, InspectionSnapshot,
    InspectionUnavailable, PlaySessionId,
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

    fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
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
        let answer = game.answers.iter().find(|(domain, _)| *domain == request.domain);
        let Some((_, records)) = answer else {
            return Err(InspectionUnavailable::UnknownDomain { domain: request.domain });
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
    project.session.new_world(Some("assets/worlds/play.acacia".to_string()));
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
    (0..64).find(|node| compiled.source_node(*node) == Some(of)).unwrap()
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
    let inspection = animator(project.graph, project.revision(), vec![row(project.clip, None)]);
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
                    acacia_binary::typed_payload::encode(PLAYBACK_ROWS_PAYLOAD, &sprite_rows).unwrap(),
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
        reading.history.iter().map(|entry| entry.frame).collect::<Vec<_>>(),
        [3, 9],
        "the history of both reads in the order it happened"
    );
    assert_eq!(sprite_rows[0].asset, Some(project.clip));
}

#[test]
fn a_row_of_a_game_leads_to_its_authored_node_while_it_runs_that_revision() {
    let InspectedPlay {
        mut project, source, ..
    } = playing();
    let node = authored_node(&project, project.authored.jump);
    let reading = InspectedAnimator {
        entity: Uuid::new_v4(),
        inspection: animator(project.graph, project.revision(), Vec::new()),
    };
    let target = reading.inspection.row_target(&row(project.clip, Some(node))).unwrap();

    assert_eq!(
        target,
        AnimationEntryTarget::Node {
            graph: project.graph,
            revision: project.revision(),
            node
        }
    );
    assert_eq!(project.session.navigate_animation_entry(source, target), Ok(()));
    assert_eq!(
        project.selected_elements(),
        [GraphElementId::Node(project.authored.jump)]
    );
}

#[test]
fn a_node_of_a_revision_the_document_has_left_is_refused() {
    let InspectedPlay {
        mut project, source, ..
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
    project.session.new_world(Some("assets/worlds/play.acacia".to_string()));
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
        mut project, source, ..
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
        mut project, source, ..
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

    let error = project.session.inspect_animation(source).unwrap_err();
    assert!(matches!(
        error,
        AnimationInspectionError::Decode { ref domain, .. }
            if domain == ANIMATION3D_INSPECTION_DOMAIN
    ));
    assert!(
        std::error::Error::source(&error)
            .and_then(|source| source.downcast_ref::<acacia_binary::BinaryError>())
            .is_some()
    );
}

#[cfg(all(feature = "graph", feature = "animation2d"))]
#[test]
fn a_reading_of_a_game_gathers_2d_skeletal_animators_and_navigates_2d_graph_nodes() {
    use acacia_animation_core::{AnimationParameterKind, LoopMode};
    use acacia_animation2d::graph::authoring::{
        ANIMATION_GRAPH_2D_DOMAIN_VERSION, AnimationGraph2DDescriptorKeys as Keys2D, animation_graph_2d_domain,
        compile_authored_animation_graph_2d,
    };
    use acacia_animation2d::inspection::{
        ANIMATION2D_SKELETAL_INSPECTION_DOMAIN, ANIMATOR2D_INSPECTION_PAYLOAD, ActiveNodeInspection2D,
        Animator2DInspection, ChannelInspection2D, DeformSlotInspection2D, MontageInspection2D, ParameterInspection2D,
        TrackEntryInspection2D,
    };
    use acacia_animation2d::tracks::TrackMixBlend;
    use acacia_core::{PortCapacity, PortDirection};
    use acacia_graph::{
        EdgeId, GraphAssetValue, GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphNode, GraphPort,
        GraphSourceDocument, GraphValue, OpaqueTable, PortId, PropertyMap, descriptor,
    };
    use acacia_value::Value;

    let InspectedPlay {
        mut project,
        game,
        source,
        ..
    } = playing();

    // Build a minimal authored 2D animation graph (`PlayClip -> Output`) and register its source asset.
    let skel_2d = AssetId::new();
    let clip_2d = AssetId::new();
    let play_node_id = NodeId::new();
    let play_out_port = PortId::new();
    let out_node_id = NodeId::new();
    let out_in_port = PortId::new();

    let mut play_props = PropertyMap::new();
    play_props.insert(
        key(Keys2D::PROPERTY_CLIP),
        GraphValue::Asset(GraphAssetValue {
            asset: clip_2d,
            expected: None,
        }),
    );
    let mut graph_doc_2d = GraphDocument::new(
        GraphId::new(),
        animation_graph_2d_domain(),
        ANIMATION_GRAPH_2D_DOMAIN_VERSION,
    );
    graph_doc_2d.settings.insert(
        key(Keys2D::PROPERTY_SKELETON),
        GraphValue::Asset(GraphAssetValue {
            asset: skel_2d,
            expected: None,
        }),
    );
    graph_doc_2d.nodes = vec![
        GraphNode {
            id: play_node_id,
            kind: descriptor(Keys2D::NODE_PLAY_CLIP).unwrap(),
            kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
            position: [0.0, 0.0],
            authored_size: None,
            parent: None,
            order: None,
            properties: play_props,
            ports: vec![GraphPort {
                id: play_out_port,
                definition: descriptor(Keys2D::PORT_PLAY_CLIP_POSE).unwrap(),
                direction: PortDirection::Output,
                data_type: descriptor(Keys2D::TYPE_POSE).unwrap(),
                capacity: PortCapacity::Multi,
                default_value: None,
                order: 0,
                extensions: OpaqueTable::new(),
            }],
            extensions: OpaqueTable::new(),
        },
        GraphNode {
            id: out_node_id,
            kind: descriptor(Keys2D::NODE_OUTPUT).unwrap(),
            kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
            position: [240.0, 0.0],
            authored_size: None,
            parent: None,
            order: None,
            properties: PropertyMap::new(),
            ports: vec![GraphPort {
                id: out_in_port,
                definition: descriptor(Keys2D::PORT_OUTPUT_INPUT).unwrap(),
                direction: PortDirection::Input,
                data_type: descriptor(Keys2D::TYPE_POSE).unwrap(),
                capacity: PortCapacity::Single,
                default_value: None,
                order: 0,
                extensions: OpaqueTable::new(),
            }],
            extensions: OpaqueTable::new(),
        },
    ];
    graph_doc_2d.edges = vec![GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys2D::EDGE_POSE).unwrap(),
        from: GraphEndpoint {
            node: play_node_id,
            port: Some(play_out_port),
        },
        to: GraphEndpoint {
            node: out_node_id,
            port: Some(out_in_port),
        },
        order: None,
        properties: PropertyMap::new(),
        extensions: OpaqueTable::new(),
    }];
    let compiled_2d = compile_authored_animation_graph_2d(&graph_doc_2d).expect("compile 2D graph");
    let rev_2d = acacia_animation2d::engine::graph_2d_revision(&compiled_2d.graph).expect("2D graph revision");
    let runtime_play_node = (0..64u32)
        .find(|&n| compiled_2d.source_node(n) == Some(play_node_id))
        .expect("compiled source node id for play_clip");

    let source_doc_2d = GraphSourceDocument::from_graph(graph_doc_2d).unwrap();
    let graph_2d_bytes = source_doc_2d.source_bytes();
    project
        .session
        .edit_context()
        .project(|svc, state| {
            acacia_editor::project::create_unimported_project_asset(
                svc,
                state,
                "assets/graphs/hero_2d.acaciadata",
                graph_2d_bytes,
            )
        })
        .unwrap();
    let graph_2d_asset_id: AssetId = project
        .session
        .snapshot()
        .assets
        .iter()
        .find(|a| a.path == "assets/graphs/hero_2d.acaciadata")
        .unwrap()
        .id
        .parse()
        .unwrap();

    let hero_2d_entity = Uuid::new_v4();
    let montage_id = AssetId::new();
    let skel_2d_inspection = Animator2DInspection {
        graph: graph_2d_asset_id,
        graph_revision: Some(rev_2d),
        speed: 1.0,
        playbacks: vec![row(clip_2d, Some(runtime_play_node))],
        tracks: vec![TrackEntryInspection2D {
            track: 0,
            clip: Some(clip_2d),
            handle: PlaybackHandle::INVALID,
            mix_blend: TrackMixBlend::Replace,
            alpha: 1.0,
            effective_weight: 1.0,
            cursor: 0.4,
            loop_mode: LoopMode::Loop,
            mixing_from_count: 0,
        }],
        active_deforms: vec![DeformSlotInspection2D {
            slot: 0,
            attachment: "cape".into(),
            vertex_count: 4,
        }],
        montages: vec![MontageInspection2D {
            slot: "UpperBody".into(),
            handle: PlaybackHandle::INVALID,
            montage: montage_id,
            weight: 0.8,
        }],
        outgoing: Vec::new(),
        channels: vec![ChannelInspection2D {
            channel: 1,
            source_node: Some(runtime_play_node),
            state: 0,
            state_name: "Run".into(),
            states: vec!["Run".into()],
            normalized_time: Some(0.4),
        }],
        transitions: Vec::new(),
        active_nodes: vec![ActiveNodeInspection2D {
            source_node: runtime_play_node,
            kind: "Clip".into(),
        }],
        parameters: vec![ParameterInspection2D {
            name: "move_x".into(),
            kind: AnimationParameterKind::Float,
            value: Value::from_f32(1.0),
        }],
    };

    game.lock().unwrap().answers = vec![(
        ANIMATION2D_SKELETAL_INSPECTION_DOMAIN,
        vec![
            record(
                hero_2d_entity,
                acacia_binary::typed_payload::encode(ANIMATOR2D_INSPECTION_PAYLOAD, &skel_2d_inspection).unwrap(),
            ),
            history_record(&[history_entry(7, hero_2d_entity)]),
        ],
    )];

    let reading = project
        .session
        .inspect_animation(source)
        .expect("inspect 2D skeletal domain");
    assert_eq!(reading.animators.len(), 1);
    assert_eq!(reading.animators[0].entity, hero_2d_entity);
    assert_eq!(reading.animators[0].inspection.graph, graph_2d_asset_id);
    assert_eq!(reading.animators[0].inspection.graph_revision, Some(rev_2d));
    assert_eq!(reading.animators[0].inspection.blending.montages.len(), 1);
    assert_eq!(reading.animators[0].inspection.pose_graph.parameters.len(), 1);
    assert_eq!(reading.history.len(), 1);

    let target = reading.animators[0]
        .inspection
        .row_target(&reading.animators[0].inspection.playbacks[0])
        .expect("2D graph node target");
    assert_eq!(project.session.navigate_animation_entry(source, target), Ok(()));
    assert_eq!(project.selected_elements(), [GraphElementId::Node(play_node_id)]);
}
