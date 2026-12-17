//! Declarative UI audio cues. An event that reaches its target notes the target
//! on its mounted instance; once the frame's styles have settled, the cue
//! system resolves each noted target against them and dispatches matching
//! requests across `acacia_ui_api::audio_cue::UIAudioCuePlayer`.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::audio_cue::{AudioCueSource, UIAudioCuePlayer, UIAudioCueRequest};
use acacia_ui_api::{UIElementId, UIEventId, UIEventKey, UIEventPhase};
use acacia_ui_style::AudioCueSlot;

use crate::dom::DomTree;
use crate::mounted::MountedDom;
use crate::{MountedUIInstance, UIDocumentStore};

/// An event that reached its target, awaiting the settled style its cue is read from.
pub(crate) struct CueTarget {
    element: UIElementId,
    key: UIEventKey,
}

struct PendingUIAudioCue {
    canvas: Entity,
    node: u32,
    event: UIEventId,
    phase: UIEventPhase,
    source: AudioCueSource,
    volume: f32,
}

fn resolve_cue_for_action(
    view: MountedDom<'_>,
    dom: &DomTree,
    node: u32,
    event_id: UIEventId,
    phase: UIEventPhase,
) -> Option<(u32, AudioCueSource, f32)> {
    if let Some((source, volume)) = view.audio_cue(node, event_id, phase) {
        return Some((node, source, volume));
    }
    if !event_id.bubbles(phase) {
        return None;
    }
    let mut current = node;
    while (current as usize) < dom.nodes.len() {
        if dom.nodes[current as usize].stop_events.contains(event_id, phase) {
            break;
        }
        let Some(parent) = dom.nodes[current as usize].parent else {
            break;
        };
        if let Some((source, volume)) = view.audio_cue(parent, event_id, phase) {
            return Some((parent, source, volume));
        }
        current = parent;
    }
    None
}

impl MountedUIInstance {
    /// Note that an event of `key` reached `element` as its target, when a cue
    /// can be authored for it. The cue itself is read after the frame's styles
    /// settle, because the event can be the one that changes them (`:hover`).
    pub(crate) fn note_cue_target(&self, element: UIElementId, key: UIEventKey) {
        if AudioCueSlot::from_event(key.id, key.phase).is_some() {
            self.cue_targets
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(CueTarget { element, key });
        }
    }

    fn take_cue_targets(&self) -> Vec<CueTarget> {
        std::mem::take(
            &mut *self
                .cue_targets
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

/// Exclusive ECS system that resolves the targets events reached since it last
/// ran against the settled styles and dispatches any matching declarative audio
/// cues through [`UIAudioCuePlayer`].
pub fn ui_audio_cue_system(world: &mut World) {
    let audible = world
        .get_resource::<UIAudioCuePlayer>()
        .is_some_and(|player| player.has_port());
    let mut pending = Vec::new();
    if let Some(store) = world.get_resource::<UIDocumentStore>() {
        for (&canvas, state) in store.iter() {
            for target in state.take_cue_targets() {
                if !audible {
                    continue;
                }
                let Ok(node) = state.resolve(target.element) else {
                    continue;
                };
                let (id, phase) = (target.key.id, target.key.phase);
                let Some((cue_node, source, volume)) =
                    resolve_cue_for_action(state.view(), state.dom(), node, id, phase)
                else {
                    continue;
                };
                if volume.is_finite() && volume > 0.0 && !source.is_none() {
                    pending.push(PendingUIAudioCue {
                        canvas,
                        node: cue_node,
                        event: id,
                        phase,
                        source,
                        volume,
                    });
                }
            }
        }
    }
    let Some(mut player) = world.remove_resource::<UIAudioCuePlayer>() else {
        return;
    };
    for cue in &pending {
        player.play(
            world,
            UIAudioCueRequest {
                canvas: cue.canvas,
                node: cue.node,
                event: cue.event,
                phase: cue.phase,
                source: &cue.source,
                volume: cue.volume,
            },
        );
    }
    world.insert_resource(player);
}
