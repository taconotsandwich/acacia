//! What running animators are doing, for a panel to show and to navigate from.
//!
//! A reading comes from the Play session or from a preview of one graph, and says
//! which. One that outlived its source is refused, and so is going from a node of
//! a graph revision to a document that has since moved on.

use acacia_animation_core::engine::SPRITE_PLAYBACK_INSPECTION_DOMAIN;
#[cfg(feature = "graph")]
use acacia_animation3d::graph::authoring::{AuthoredAnimationGraph, compile_authored_animation_graph};
use acacia_animation3d::inspection::{
    ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimationEntryTarget, AnimationPreviewError,
    AnimatorInspection,
};
use acacia_binary::typed_payload;
use acacia_core::AssetId;
use acacia_core::playback::{PLAYBACK_HISTORY_PAYLOAD, PLAYBACK_ROWS_PAYLOAD, PlaybackHistoryEntry, PlaybackRow};
#[cfg(feature = "graph")]
use acacia_graph::{GraphDocument, GraphId};
#[cfg(feature = "graph")]
use acacia_graph_editor::session::GraphEditing;
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use acacia_editor::session::{EditorCommandResult, EditorCommandStatus, EditorSession, PreviewOwnerId};
use acacia_inspection::{
    InspectionRequest, InspectionSnapshot, InspectionTransport, InspectionUnavailable, PlaySessionId,
};

#[cfg(feature = "graph")]
use super::preview::AnimationPreviewSession;
use super::preview::inspect_animator_preview;
#[cfg(feature = "animation2d")]
use super::sprite_inspection::sprite_preview_owner;

/// Where a reading comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationInspectionSource {
    Playing(PlaySessionId),
    Preview(PreviewOwnerId),
}

impl std::fmt::Display for AnimationInspectionSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Playing(session) => write!(formatter, "play:{session}"),
            Self::Preview(owner) => write!(formatter, "preview:{owner}"),
        }
    }
}

/// One frame of everything animating in a source.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationInspection {
    pub source: AnimationInspectionSource,
    pub frame: u64,
    pub animators: Vec<InspectedAnimator>,
    pub sprites: Vec<InspectedSprite>,
    pub history: Vec<PlaybackHistoryEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InspectedAnimator {
    pub entity: Uuid,
    pub inspection: AnimatorInspection,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InspectedSprite {
    pub entity: Uuid,
    pub playbacks: Vec<PlaybackRow>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AnimationInspectionError {
    #[error("the session this reading came from has ended")]
    StaleSession,
    #[error("graph {graph} ran as revision {inspected}, but is now authored as revision {authored}")]
    StaleGraph {
        graph: AssetId,
        inspected: u64,
        authored: u64,
    },
    #[error("no node of the authored graph became running node {node}")]
    NodeNotAuthored { node: u32 },
    #[error("{0}")]
    Unavailable(InspectionUnavailable),
    #[error("{domain} answered with a record this editor cannot read: {source}")]
    Decode {
        domain: String,
        #[source]
        source: acacia_binary::BinaryError,
    },
    #[error("{0}")]
    Graph(String),
    #[error("{0}")]
    Selection(String),
    #[error("no animation preview is open")]
    NoPreview,
    #[error("no Graph asset is open to preview")]
    NoGraphOpen,
    #[error("a preview cannot open while Play runs")]
    PlayRunning,
    #[error("graph {graph} is a behavior graph: its leaves run managed code, so it runs in Play")]
    RunsInPlay { graph: AssetId },
    #[error(transparent)]
    Preview(#[from] AnimationPreviewError),
}

fn read_records(
    snapshot: &InspectionSnapshot,
    reading: &mut AnimationInspection,
) -> Result<(), AnimationInspectionError> {
    let domain = snapshot.domain.as_str();
    reading.frame = reading.frame.max(snapshot.frame);
    for record in &snapshot.records {
        let entity = record.identity.entity;
        if entity.is_nil() {
            let history: Vec<PlaybackHistoryEntry> = decode_payload(domain, PLAYBACK_HISTORY_PAYLOAD, &record.payload)?;
            reading.history.extend(history);
        } else if domain == ANIMATION3D_INSPECTION_DOMAIN {
            reading.animators.push(InspectedAnimator {
                entity,
                inspection: decode_payload(domain, ANIMATOR_INSPECTION_PAYLOAD, &record.payload)?,
            });
        } else {
            reading.sprites.push(InspectedSprite {
                entity,
                playbacks: decode_payload(domain, PLAYBACK_ROWS_PAYLOAD, &record.payload)?,
            });
        }
    }
    Ok(())
}

fn decode_payload<T: DeserializeOwned>(
    domain: &str,
    payload_type: &str,
    bytes: &[u8],
) -> Result<T, AnimationInspectionError> {
    typed_payload::decode(payload_type, bytes).map_err(|source| AnimationInspectionError::Decode {
        domain: domain.to_owned(),
        source,
    })
}

/// Already standing on an entry is as good as reaching it.
fn selected(result: EditorCommandResult) -> Result<(), AnimationInspectionError> {
    if result.status == EditorCommandStatus::Failed {
        Err(AnimationInspectionError::Selection(result.message))
    } else {
        Ok(())
    }
}

#[cfg(feature = "graph")]
fn compile_authored(document: &GraphDocument) -> Result<AuthoredAnimationGraph, AnimationInspectionError> {
    compile_authored_animation_graph(document).map_err(|failure| AnimationInspectionError::Graph(failure.to_string()))
}

/// What is animating, read from Play or from the open preview, and where its entries were authored.
pub trait AnimationInspecting {
    /// Where a reading can come from now: the Play session, else the open preview.
    fn animation_inspection_source(&self) -> Option<AnimationInspectionSource>;

    /// Read `source`. It must still be running.
    fn inspect_animation(
        &mut self,
        source: AnimationInspectionSource,
    ) -> Result<AnimationInspection, AnimationInspectionError>;

    /// Show where a runtime entry of `source` was authored. A node leads to the
    /// document it came from only while that document is still that revision: its
    /// id may name another node, or none, in any other.
    fn navigate_animation_entry(
        &mut self,
        source: AnimationInspectionSource,
        target: AnimationEntryTarget,
    ) -> Result<(), AnimationInspectionError>;
}

impl AnimationInspecting for EditorSession {
    fn animation_inspection_source(&self) -> Option<AnimationInspectionSource> {
        self.active_inspection_session()
            .map(AnimationInspectionSource::Playing)
            .or_else(|| open_animation_preview(self).map(AnimationInspectionSource::Preview))
    }

    fn inspect_animation(
        &mut self,
        source: AnimationInspectionSource,
    ) -> Result<AnimationInspection, AnimationInspectionError> {
        ensure_animation_source(self, source)?;
        match source {
            AnimationInspectionSource::Playing(session) => inspect_animation_in_play(self, session),
            AnimationInspectionSource::Preview(owner) => inspect_animator_preview(self, owner),
        }
    }

    fn navigate_animation_entry(
        &mut self,
        source: AnimationInspectionSource,
        target: AnimationEntryTarget,
    ) -> Result<(), AnimationInspectionError> {
        ensure_animation_source(self, source)?;
        match target {
            AnimationEntryTarget::Asset(asset) => selected(self.select_asset(&asset.to_string())),
            AnimationEntryTarget::Node { graph, revision, node } => {
                #[cfg(feature = "graph")]
                {
                    let (document, authored) = authored_animation_graph(self, graph, revision)?;
                    let element = authored
                        .source_node(node)
                        .ok_or(AnimationInspectionError::NodeNotAuthored { node })?;
                    selected(
                        self.graphs_mut()
                            .reveal_graph_node(&document.to_string(), &element.to_string()),
                    )
                }
                #[cfg(not(feature = "graph"))]
                {
                    let _ = (graph, revision, node);
                    Err(AnimationInspectionError::Graph(
                        "animation graphs are not enabled".to_owned(),
                    ))
                }
            }
        }
    }
}

/// The preview a reading comes from when Play is not running: the graph's, else
/// the sprite clip's.
fn open_animation_preview(session: &EditorSession) -> Option<PreviewOwnerId> {
    #[cfg(feature = "animation2d")]
    let sprite_clip = sprite_preview_owner(session);
    #[cfg(not(feature = "animation2d"))]
    let sprite_clip = None;
    #[cfg(feature = "graph")]
    let graph = session.preview::<AnimationPreviewSession>().map(|(owner, _)| owner);
    #[cfg(not(feature = "graph"))]
    let graph = None;
    graph.or(sprite_clip)
}

fn ensure_animation_source(
    editor: &EditorSession,
    source: AnimationInspectionSource,
) -> Result<(), AnimationInspectionError> {
    let running = match source {
        AnimationInspectionSource::Playing(session) => editor.active_inspection_session() == Some(session),
        AnimationInspectionSource::Preview(owner) => open_animation_preview(editor) == Some(owner),
    };
    if running {
        Ok(())
    } else {
        Err(AnimationInspectionError::StaleSession)
    }
}

fn inspect_animation_in_play(
    editor: &mut EditorSession,
    session: PlaySessionId,
) -> Result<AnimationInspection, AnimationInspectionError> {
    let mut reading = AnimationInspection {
        source: AnimationInspectionSource::Playing(session),
        frame: 0,
        animators: Vec::new(),
        sprites: Vec::new(),
        history: Vec::new(),
    };
    let mut unknown = None;
    let domains = [ANIMATION3D_INSPECTION_DOMAIN, SPRITE_PLAYBACK_INSPECTION_DOMAIN];
    let mut answered = false;
    for domain in domains {
        let request = InspectionRequest {
            session,
            domain: domain.to_owned(),
            query: Vec::new(),
        };
        match InspectionTransport::capture(editor, request) {
            Ok(snapshot) => {
                answered = true;
                read_records(&snapshot, &mut reading)?;
            }
            // A session built without this package has nothing of it to read.
            Err(error @ InspectionUnavailable::UnknownDomain { .. }) => unknown = Some(error),
            Err(InspectionUnavailable::StaleSession { .. }) => {
                return Err(AnimationInspectionError::StaleSession);
            }
            Err(error) => return Err(AnimationInspectionError::Unavailable(error)),
        }
    }
    match unknown {
        Some(error) if !answered => Err(AnimationInspectionError::Unavailable(error)),
        _ => {
            reading.history.sort_by_key(|entry| entry.frame);
            Ok(reading)
        }
    }
}

/// `graph` as authored now and the document that holds it, provided it is the
/// revision that ran. The open document decides when it is that graph, since
/// that is where a node leads.
#[cfg(feature = "graph")]
pub(super) fn authored_animation_graph(
    session: &EditorSession,
    graph: AssetId,
    revision: u64,
) -> Result<(GraphId, AuthoredAnimationGraph), AnimationInspectionError> {
    let graphs = session.graphs();
    let (document, authored) = match graphs.open_graph_document(graph) {
        Some(document) => (document.id, compile_authored(document)?),
        None => {
            let (_, _, source) =
                acacia_graph_editor::project::open_graph_asset_source(session.editor_state(), &graph.to_string())
                    .map_err(|error| AnimationInspectionError::Graph(error.to_string()))?;
            (source.graph().id, compile_authored(source.graph())?)
        }
    };
    let authored_revision = acacia_animation3d::engine::graph_revision(&authored.graph)
        .map_err(|error| AnimationInspectionError::Graph(error.to_string()))?;
    if authored_revision != revision {
        return Err(AnimationInspectionError::StaleGraph {
            graph,
            inspected: revision,
            authored: authored_revision,
        });
    }
    Ok((document, authored))
}
