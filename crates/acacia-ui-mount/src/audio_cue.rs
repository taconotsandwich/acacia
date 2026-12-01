//! Declarative UI audio cue dispatch over the unified `acacia-events` stream.
//!
//! UI declares this port without depending on `acacia-audio`: when an audio
//! package or composition root attaches a [`UiAudioCuePort`],
//! [`ui_audio_cue_system`] resolves UI events from [`EngineEventQueue`] against
//! each mounted node's styles and attributes and forwards matching requests to the
//! port. When no port is attached, the system advances its cursor and returns as
//! a no-op.

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_events::{EngineEventQueue, EventBlock};
use acacia_ui_api::{UiEventId, UiEventPhase};
use acacia_ui_style::AudioCueSource;

use crate::action_events::decode_ui_action_entry;
use crate::dom::DomTree;
use crate::mounted::{MountedDom, UiDocumentStore};

/// One resolved audio cue playback request emitted from a UI event.
#[derive(Debug, Clone, PartialEq)]
pub struct UiAudioCueRequest<'a> {
    pub canvas: Entity,
    pub node: u32,
    pub event: UiEventId,
    pub phase: UiEventPhase,
    pub source: &'a AudioCueSource,
    pub volume: f32,
}

/// Port fulfilled by the audio package or composition root to play UI cues.
pub trait UiAudioCuePort: Send + Sync {
    /// Plays one resolved UI audio cue request in `world`.
    fn play(&mut self, world: &World, request: UiAudioCueRequest<'_>);
}

/// ECS resource holding the optional audio cue port and incremental stream cursor.
#[derive(Default)]
pub struct UiAudioCuePlayer {
    port: Option<Box<dyn UiAudioCuePort>>,
    cursor: u64,
}

impl Resource for UiAudioCuePlayer {}

impl UiAudioCuePlayer {
    /// Creates an empty player whose system is a graceful no-op until a port is attached.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a player wired with `port`.
    pub fn with_port(port: impl UiAudioCuePort + 'static) -> Self {
        Self {
            port: Some(Box::new(port)),
            cursor: 0,
        }
    }

    /// Attaches or replaces the cue playback port.
    pub fn set_port(&mut self, port: impl UiAudioCuePort + 'static) {
        self.port = Some(Box::new(port));
    }

    /// Removes the attached port so subsequent UI cues become no-ops.
    pub fn clear_port(&mut self) {
        self.port = None;
    }

    /// Whether an audio backend port is currently attached.
    pub fn has_port(&self) -> bool {
        self.port.is_some()
    }

    /// Sequence cursor of the next unread event in [`EngineEventQueue`].
    pub fn cursor(&self) -> u64 {
        self.cursor
    }
}

struct PendingUiAudioCue {
    canvas: Entity,
    node: u32,
    event: UiEventId,
    phase: UiEventPhase,
    source: AudioCueSource,
    volume: f32,
}

fn bubbles_cue_lookup(event: UiEventId) -> bool {
    matches!(
        event,
        UiEventId::Press
            | UiEventId::Click
            | UiEventId::Submit
            | UiEventId::Change
            | UiEventId::Command
            | UiEventId::Drag
            | UiEventId::DragOver
    )
}

fn resolve_cue_for_action(
    view: MountedDom<'_>,
    dom: &DomTree,
    node: u32,
    event: UiEventId,
    phase: UiEventPhase,
) -> Option<(u32, AudioCueSource, f32)> {
    if let Some((source, volume)) = view.audio_cue(node, event, phase) {
        return Some((node, source, volume));
    }
    if !bubbles_cue_lookup(event) {
        return None;
    }
    let bit = event.bit();
    let mut current = node;
    while (current as usize) < dom.nodes.len() {
        if dom.nodes[current as usize].stop_events & bit != 0 {
            break;
        }
        let Some(parent) = dom.nodes[current as usize].parent else {
            break;
        };
        if let Some((source, volume)) = view.audio_cue(parent, event, phase) {
            return Some((parent, source, volume));
        }
        current = parent;
    }
    None
}

/// Exclusive ECS system that reads UI events from [`EngineEventQueue`] once per
/// frame and dispatches any matching declarative audio cues through [`UiAudioCuePlayer`].
pub fn ui_audio_cue_system(world: &mut World) {
    let Some(mut player) = world.remove_resource::<UiAudioCuePlayer>() else {
        return;
    };

    let mut pending = Vec::new();
    let next_cursor = {
        let resources = world.resources();
        let Some(queue) = resources.borrow::<EngineEventQueue>() else {
            world.insert_resource(player);
            return;
        };
        let next = queue.next_cursor();
        if player.port.is_some()
            && let Some(store) = resources.borrow::<UiDocumentStore>()
        {
            let start = player.cursor.max(queue.oldest_cursor());
            for entry in queue.iter_from(EventBlock::UI_MASK, start) {
                let Some((record, _)) = decode_ui_action_entry(entry) else {
                    continue;
                };
                if record.event.source != record.event.origin {
                    continue;
                }
                let Some(state) = store.get(record.canvas) else {
                    continue;
                };
                let Ok(node) = state.resolve(record.event.origin) else {
                    continue;
                };
                let view = state.view();
                let Some((cue_node, source, volume)) =
                    resolve_cue_for_action(view, state.dom(), node, record.event.event, record.event.phase)
                else {
                    continue;
                };
                if volume.is_finite() && volume > 0.0 && !source.is_none() {
                    pending.push(PendingUiAudioCue {
                        canvas: record.canvas,
                        node: cue_node,
                        event: record.event.event,
                        phase: record.event.phase,
                        source,
                        volume,
                    });
                }
            }
        }
        next
    };

    player.cursor = next_cursor;
    if let Some(port) = player.port.as_deref_mut() {
        for cue in &pending {
            port.play(
                world,
                UiAudioCueRequest {
                    canvas: cue.canvas,
                    node: cue.node,
                    event: cue.event,
                    phase: cue.phase,
                    source: &cue.source,
                    volume: cue.volume,
                },
            );
        }
    }
    world.insert_resource(player);
}
