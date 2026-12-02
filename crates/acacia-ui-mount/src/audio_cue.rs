//! Resolves declarative UI audio cues against `EngineEventQueue` and dispatches
//! matching requests across `acacia_ui_api::audio_cue::UiAudioCuePlayer`.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_events::{EngineEventQueue, EventBlock};
use acacia_ui_api::audio_cue::{AudioCueSource, UiAudioCuePlayer, UiAudioCueRequest};
use acacia_ui_api::{UiEventId, UiEventPhase};

use crate::action_events::decode_ui_action_entry;
use crate::dom::DomTree;
use crate::mounted::{MountedDom, UiDocumentStore};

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
        if player.has_port()
            && let Some(store) = resources.borrow::<UiDocumentStore>()
        {
            let start = player.cursor().max(queue.oldest_cursor());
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

    player.set_cursor(next_cursor);
    if player.has_port() {
        for cue in &pending {
            player.play(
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
