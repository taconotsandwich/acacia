//! Runtime inspection provider and recorder for 2D skeletal [`Animator2D`]
//! entities (`"acacia.animation2d.skeletal"`), kept in its own domain so
//! `"acacia.animation2d"` remains exclusively [`super::SpriteInspectionProvider`].

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_animation_core::engine::{
    animation_parameters_bools, animation_parameters_floats, animation_parameters_ints, animation_parameters_triggers,
    parameter_layout_bool_names, parameter_layout_float_names, parameter_layout_int_names,
    parameter_layout_trigger_names,
};
use acacia_animation_core::{AnimationParameterKind, AnimationParameters, LoopMode, ParameterLayout};
use acacia_app::{App, Time};
use acacia_binary::typed_payload;
use acacia_core::playback::{
    PlaybackContribution, PlaybackEntry, PlaybackHandle, PlaybackHistory, PlaybackOwner, PlaybackPhase, PlaybackResult,
    PlaybackRow,
};
use acacia_core::{AssetId, Resource};
use acacia_ecs::{IncludeInactive, Phase, ScheduleNodeKey, World};
use acacia_inspection::{
    GraphRevision, InspectionProvider, InspectionProviderError, InspectionRecord, history_record, identity,
};
use acacia_loader::AssetServer;
use acacia_value::Value;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::graph::eval::{
    CHANNEL_CURRENT_OFFSET, CHANNEL_DURATION_OFFSET, CHANNEL_ELAPSED_OFFSET, CHANNEL_PREVIOUS_OFFSET,
    CHANNEL_TARGET_OFFSET, read_f32, read_u16,
};
use crate::graph::node::{AnimationGraph2D, GraphNode2D, PLAYBACK_CHANNEL_NO_TARGET_2D};
use crate::skeletal_animator::{ANIM_EVALUATE_2D_SET, Animator2D};
use crate::tracks::{AnimationClip2D, TrackEntry2D, TrackMixBlend};

/// Inspection domain answered by [`Animator2DInspectionProvider`].
pub const ANIMATION2D_SKELETAL_INSPECTION_DOMAIN: &str = "acacia.animation2d.skeletal";
/// Typed payload identifier for an encoded [`Animator2DInspection`].
pub const ANIMATOR2D_INSPECTION_PAYLOAD: &str = "acacia.animation2d.inspection.animator";

const SKELETAL_RECORD_SYSTEM: &str = "Animator2DInspectionRecord";
const SKELETAL_RECORD_KEY: ScheduleNodeKey = ScheduleNodeKey::new(0x4143_414e_494d_3244, 2);

/// One active track entry on [`crate::tracks::TrackMixer2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackEntryInspection2D {
    pub track: u32,
    pub clip: Option<AssetId>,
    pub handle: PlaybackHandle,
    pub mix_blend: TrackMixBlend,
    pub alpha: f32,
    pub effective_weight: f32,
    pub cursor: f32,
    pub loop_mode: LoopMode,
    pub mixing_from_count: u32,
}

/// One active per-instance FFD deform buffer on [`crate::tracks::DeformState2D`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeformSlotInspection2D {
    pub slot: u16,
    pub attachment: String,
    pub vertex_count: u32,
}

/// One active montage instance on [`Animator2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MontageInspection2D {
    pub slot: String,
    pub handle: PlaybackHandle,
    pub montage: AssetId,
    pub weight: f32,
}

/// One fading outgoing playback with no remaining authority.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutgoingInspection2D {
    pub handle: PlaybackHandle,
    pub asset: Option<AssetId>,
    pub weight: Option<f32>,
}

/// One compiled `PlaybackChannel` node's live state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelInspection2D {
    pub channel: u32,
    pub source_node: Option<u32>,
    pub state: u16,
    pub state_name: String,
    pub states: Vec<String>,
    pub normalized_time: Option<f32>,
}

/// One running crossfade transition on a 2D `PlaybackChannel`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionInspection2D {
    pub channel: u32,
    pub source_node: Option<u32>,
    pub from_state: u16,
    pub from: String,
    pub to_state: u16,
    pub to: String,
    pub progress: f32,
    pub from_frozen_pose: bool,
}

/// One active authored node in [`AnimationGraph2D`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveNodeInspection2D {
    pub source_node: u32,
    pub kind: String,
}

/// One live parameter value on [`Animator2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParameterInspection2D {
    pub name: String,
    pub kind: AnimationParameterKind,
    pub value: Value,
}

/// One [`Animator2D`] reading after one frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Animator2DInspection {
    pub graph: AssetId,
    pub graph_revision: Option<u64>,
    pub speed: f32,
    pub playbacks: Vec<PlaybackRow>,
    pub tracks: Vec<TrackEntryInspection2D>,
    pub active_deforms: Vec<DeformSlotInspection2D>,
    pub montages: Vec<MontageInspection2D>,
    pub outgoing: Vec<OutgoingInspection2D>,
    pub channels: Vec<ChannelInspection2D>,
    pub transitions: Vec<TransitionInspection2D>,
    pub active_nodes: Vec<ActiveNodeInspection2D>,
    pub parameters: Vec<ParameterInspection2D>,
}

/// Runtime inspection provider for [`Animator2D`].
pub struct Animator2DInspectionProvider;

/// Build an [`Animator2DInspectionProvider`].
pub fn animator_2d_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(Animator2DInspectionProvider)
}

impl InspectionProvider for Animator2DInspectionProvider {
    fn domain(&self) -> &str {
        ANIMATION2D_SKELETAL_INSPECTION_DOMAIN
    }

    fn prepare(&self, app: &mut App) {
        install_animator_2d_inspection(app);
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let Some(recorder) = world.get_resource::<Animator2DInspectionRecorder>() else {
            return Ok(Vec::new());
        };
        let mut records: Vec<InspectionRecord> = recorder
            .animators()
            .map(|(entity, inspection)| {
                let revision = (inspection.graph != AssetId::NIL)
                    .then_some(inspection.graph_revision)
                    .flatten()
                    .map(|revision| GraphRevision {
                        graph: inspection.graph.value(),
                        revision,
                    });
                Ok(InspectionRecord {
                    identity: identity(entity, revision),
                    payload: typed_payload::encode(ANIMATOR2D_INSPECTION_PAYLOAD, inspection)?,
                })
            })
            .collect::<Result<_, InspectionProviderError>>()?;
        records.push(history_record(recorder.history())?);
        Ok(records)
    }
}

/// Latest recorded [`Animator2DInspection`] per entity and shared [`PlaybackHistory`].
#[derive(Debug, Default)]
pub struct Animator2DInspectionRecorder {
    animators: BTreeMap<Uuid, Animator2DInspection>,
    history: PlaybackHistory,
}

impl Resource for Animator2DInspectionRecorder {}

impl Animator2DInspectionRecorder {
    pub fn animators(&self) -> impl Iterator<Item = (Uuid, &Animator2DInspection)> {
        self.animators.iter().map(|(entity, inspection)| (*entity, inspection))
    }

    pub fn history(&self) -> &PlaybackHistory {
        &self.history
    }
}

/// Installs [`Animator2DInspectionRecorder`] in `Phase::LateUpdate` ordered after
/// [`ANIM_EVALUATE_2D_SET`].
pub fn install_animator_2d_inspection(app: &mut App) {
    if app.world.get_resource::<Animator2DInspectionRecorder>().is_none() {
        app.add_resource(Animator2DInspectionRecorder::default());
    }
    app.schedule.upsert_exclusive_system(
        Phase::LateUpdate,
        SKELETAL_RECORD_KEY,
        SKELETAL_RECORD_SYSTEM,
        record_skeletal_animators,
    );
    app.schedule
        .configure_set_order(Phase::LateUpdate, ANIM_EVALUATE_2D_SET, SKELETAL_RECORD_SYSTEM);
}

fn record_skeletal_animators(world: &mut World) {
    let frame = world.get_resource::<Time>().map_or(0, |time| time.frame_count());
    let mut unnamed = Vec::new();
    world.for_each_instance::<Animator2D>(IncludeInactive, |entity, _| unnamed.push(entity));
    for entity in unnamed {
        if world.get_entity_id(entity).is_none() {
            world.assign_id(entity);
        }
    }

    let mut current = BTreeMap::new();
    {
        let world_ref = &*world;
        let server = world_ref.get_resource::<AssetServer>();
        let recorder = world_ref.resource::<Animator2DInspectionRecorder>();
        world_ref.for_each_instance::<Animator2D>(IncludeInactive, |entity, animator| {
            let Some(id) = world_ref.get_entity_id(entity) else {
                return;
            };
            let previous = recorder.animators.get(&id);
            current.insert(id, read_animator_2d(animator, server.as_deref(), previous));
        });
    }

    let mut recorder = world.resource_mut::<Animator2DInspectionRecorder>();
    let recorder_mut = &mut *recorder;
    for (entity, now) in &current {
        let prev_rows = recorder_mut
            .animators
            .get(entity)
            .map_or(&[][..], |prev| prev.playbacks.as_slice());
        recorder_mut.history.observe(frame, *entity, prev_rows, &now.playbacks);
    }
    let gone: Vec<(Uuid, Vec<PlaybackRow>)> = recorder_mut
        .animators
        .iter()
        .filter(|(entity, _)| !current.contains_key(*entity))
        .map(|(entity, prev)| (*entity, prev.playbacks.clone()))
        .collect();
    for (entity, rows) in gone {
        recorder_mut.history.observe_gone(frame, entity, &rows);
    }
    recorder_mut.animators = current;
}

fn resolve_graph(animator: &Animator2D, server: Option<&AssetServer>) -> Option<Arc<AnimationGraph2D>> {
    if let Some(synced) = &animator.last_synced_graph {
        return Some(Arc::clone(synced));
    }
    if let Some(loaded) = animator.graph_instance.graph.get() {
        return Some(loaded);
    }
    let graph_id = animator.graph_instance.graph_id();
    if graph_id != AssetId::NIL
        && let Some(s) = server
    {
        return s.get_handle::<AnimationGraph2D>(graph_id).and_then(|h| h.get());
    }
    None
}

fn read_animator_2d(
    animator: &Animator2D,
    server: Option<&AssetServer>,
    previous: Option<&Animator2DInspection>,
) -> Animator2DInspection {
    let graph_id = animator.graph_instance.graph_id();
    let graph = resolve_graph(animator, server);
    let graph_revision = graph.as_deref().and_then(AnimationGraph2D::revision);

    let mut tracks = Vec::new();
    for track_idx in 0..animator.mixer.track_count() {
        if let Some(entry) = animator.mixer.track(track_idx) {
            let fade_progress = if entry.mix_duration > 0.0 {
                (entry.mix_time / entry.mix_duration).clamp(0.0, 1.0)
            } else {
                1.0
            };
            tracks.push(TrackEntryInspection2D {
                track: track_idx as u32,
                clip: entry.clip_id(),
                handle: entry.playback,
                mix_blend: entry.mix_blend(),
                alpha: entry.alpha(),
                effective_weight: entry.alpha() * fade_progress,
                cursor: entry.cursor,
                loop_mode: entry.loop_mode(),
                mixing_from_count: entry.mixing_from.len() as u32,
            });
        }
    }

    let mut active_deforms = Vec::new();
    animator.deform_state().for_each_active(|slot, attachment, offsets| {
        active_deforms.push(DeformSlotInspection2D {
            slot,
            attachment: attachment.to_owned(),
            vertex_count: offsets.len() as u32,
        });
    });

    let mut montages: Vec<MontageInspection2D> = animator
        .montage_instances
        .iter()
        .map(|(slot, inst)| MontageInspection2D {
            slot: slot.clone(),
            handle: inst.handle,
            montage: inst.montage_id,
            weight: inst.blend_weight,
        })
        .collect();
    montages.sort_by(|a, b| a.slot.cmp(&b.slot));

    let (channels, transitions, active_nodes) = read_graph_state(animator, graph.as_deref());
    let parameters = read_parameters(&animator.parameter_layout, &animator.parameters);

    let mut playbacks: Vec<PlaybackRow> = animator
        .playbacks()
        .entries()
        .map(|entry| build_playback_row(animator, graph.as_deref(), server, previous, entry))
        .collect();
    if let Some(prev) = previous {
        playbacks.extend(animator.playbacks().reclaimed_since(&prev.playbacks));
    }

    // Also surface any unowned track playback under PlaybackHandle::INVALID.
    for t in &tracks {
        if !t.handle.is_valid() {
            playbacks.push(PlaybackRow {
                handle: PlaybackHandle::INVALID,
                owner: PlaybackOwner::NONE,
                asset: t.clip,
                source_node: None,
                time: Some(t.cursor),
                progress: clip_progress(server, animator, t.clip, t.cursor),
                phase: if animator.speed() > 0.0 {
                    PlaybackPhase::Playing
                } else {
                    PlaybackPhase::Paused
                },
                result: PlaybackResult::Unknown,
                contribution: PlaybackContribution::Active,
            });
        }
    }

    let outgoing: Vec<OutgoingInspection2D> = playbacks
        .iter()
        .filter(|row| row.contribution == PlaybackContribution::Outgoing)
        .map(|row| {
            let mont_weight = animator
                .outgoing_montages
                .iter()
                .find(|m| m.instance.handle == row.handle)
                .map(|m| m.instance.blend_weight);
            OutgoingInspection2D {
                handle: row.handle,
                asset: row.asset,
                weight: mont_weight,
            }
        })
        .collect();

    Animator2DInspection {
        graph: graph_id,
        graph_revision,
        speed: animator.speed(),
        playbacks,
        tracks,
        active_deforms,
        montages,
        outgoing,
        channels,
        transitions,
        active_nodes,
        parameters,
    }
}

fn clip_progress(
    server: Option<&AssetServer>,
    animator: &Animator2D,
    clip_id: Option<AssetId>,
    cursor: f32,
) -> Option<f32> {
    let id = clip_id?;
    if id == AssetId::NIL {
        return None;
    }
    let clip = animator
        .clip_handles
        .get(&id.value())
        .and_then(|h| h.get())
        .or_else(|| server?.get_handle::<AnimationClip2D>(id)?.get())?;
    let dur = clip.duration();
    (dur > 0.0).then(|| (cursor / dur).clamp(0.0, 1.0))
}

fn find_entry_in_tree(entry: &TrackEntry2D, handle: PlaybackHandle) -> Option<&TrackEntry2D> {
    if entry.playback == handle {
        return Some(entry);
    }
    for child in &entry.mixing_from {
        if let Some(found) = find_entry_in_tree(child, handle) {
            return Some(found);
        }
    }
    None
}

fn build_playback_row(
    animator: &Animator2D,
    graph: Option<&AnimationGraph2D>,
    server: Option<&AssetServer>,
    previous: Option<&Animator2DInspection>,
    entry: PlaybackEntry,
) -> PlaybackRow {
    let before = previous.and_then(|p| p.playbacks.iter().find(|r| r.handle == entry.handle));

    for track_idx in 0..animator.mixer.track_count() {
        if let Some(top) = animator.mixer.track(track_idx)
            && let Some(found) = find_entry_in_tree(top, entry.handle)
        {
            let phase = if entry.result.is_terminal() {
                PlaybackPhase::Holding
            } else if animator.speed() > 0.0 && found.time_scale() > 0.0 {
                PlaybackPhase::Playing
            } else {
                PlaybackPhase::Paused
            };
            return PlaybackRow {
                handle: entry.handle,
                owner: entry.owner,
                asset: found.clip_id(),
                source_node: None,
                time: Some(found.cursor),
                progress: clip_progress(server, animator, found.clip_id(), found.cursor),
                phase,
                result: entry.result,
                contribution: entry.contribution,
            };
        }
    }

    if let Some(mont) = animator
        .montage_instances
        .values()
        .find(|m| m.handle == entry.handle)
        .or_else(|| {
            animator
                .outgoing_montages
                .iter()
                .find(|m| m.instance.handle == entry.handle)
                .map(|m| &m.instance)
        })
    {
        return PlaybackRow {
            handle: entry.handle,
            owner: entry.owner,
            asset: Some(mont.montage_id),
            source_node: None,
            time: Some(mont.cursor),
            progress: None,
            phase: if entry.result.is_terminal() {
                PlaybackPhase::Ended
            } else {
                PlaybackPhase::Playing
            },
            result: entry.result,
            contribution: entry.contribution,
        };
    }

    if let Some(g) = graph {
        for (node_idx, node) in g.nodes.iter().enumerate() {
            let GraphNode2D::PlaybackChannel { id, .. } = node else {
                continue;
            };
            if let Some(ch) = animator.graph_instance.runtime.playback_channels.get(id)
                && ch.handles().any(|h| h == entry.handle)
            {
                let src = g
                    .state_metadata
                    .get(node_idx)
                    .and_then(|m| (m.source_id != 0).then_some(m.source_id));
                let is_active = ch.active.is_some_and(|a| a.handle == entry.handle);
                let phase = if entry.result.is_terminal() {
                    PlaybackPhase::Ended
                } else if is_active {
                    PlaybackPhase::Playing
                } else {
                    PlaybackPhase::Queued
                };
                return PlaybackRow {
                    handle: entry.handle,
                    owner: entry.owner,
                    asset: before.and_then(|r| r.asset),
                    source_node: src,
                    time: before.and_then(|r| r.time),
                    progress: before.and_then(|r| r.progress),
                    phase,
                    result: entry.result,
                    contribution: entry.contribution,
                };
            }
        }
    }

    PlaybackRow {
        handle: entry.handle,
        owner: entry.owner,
        asset: before.and_then(|r| r.asset),
        source_node: before.and_then(|r| r.source_node),
        time: before.and_then(|r| r.time),
        progress: before.and_then(|r| r.progress),
        phase: if entry.result.is_terminal() {
            PlaybackPhase::Ended
        } else {
            PlaybackPhase::Queued
        },
        result: entry.result,
        contribution: entry.contribution,
    }
}

fn read_graph_state(
    animator: &Animator2D,
    graph: Option<&AnimationGraph2D>,
) -> (
    Vec<ChannelInspection2D>,
    Vec<TransitionInspection2D>,
    Vec<ActiveNodeInspection2D>,
) {
    let Some(g) = graph else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let blob = &animator.graph_instance.state;
    let mut channels = Vec::new();
    let mut transitions = Vec::new();
    let mut idle_nodes = vec![false; g.nodes.len()];

    for (node_idx, node) in g.nodes.iter().enumerate() {
        let GraphNode2D::PlaybackChannel {
            id,
            states,
            state_offset,
            ..
        } = node
        else {
            continue;
        };
        let source_node = g
            .state_metadata
            .get(node_idx)
            .and_then(|m| (m.source_id != 0).then_some(m.source_id));
        let cur = read_u16(blob, *state_offset + CHANNEL_CURRENT_OFFSET);
        let prev = read_u16(blob, *state_offset + CHANNEL_PREVIOUS_OFFSET);
        let target = read_u16(blob, *state_offset + CHANNEL_TARGET_OFFSET);
        let elapsed = read_f32(blob, *state_offset + CHANNEL_ELAPSED_OFFSET);
        let duration = read_f32(blob, *state_offset + CHANNEL_DURATION_OFFSET);

        let state_name = |idx: u16| -> String {
            states
                .get(usize::from(idx))
                .map_or_else(String::new, |s| s.name.clone())
        };
        let all_names: Vec<String> = states.iter().map(|s| s.name.clone()).collect();
        let in_fade = target != PLAYBACK_CHANNEL_NO_TARGET_2D && usize::from(target) < states.len();

        for (st_idx, st) in states.iter().enumerate() {
            let runs = st_idx == usize::from(cur)
                || (in_fade && (st_idx == usize::from(prev) || st_idx == usize::from(target)));
            if !runs {
                for inner in st.nodes.clone() {
                    if let Some(flag) = idle_nodes.get_mut(usize::from(inner)) {
                        *flag = true;
                    }
                }
            }
        }

        let shown_state = if in_fade { target } else { cur };
        channels.push(ChannelInspection2D {
            channel: *id,
            source_node,
            state: shown_state,
            state_name: state_name(shown_state),
            states: all_names,
            normalized_time: None,
        });

        if in_fade {
            let progress = if duration > 0.0 {
                (elapsed / duration).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let frozen = animator
                .graph_instance
                .runtime
                .channel_fade_poses
                .contains_key(state_offset);
            transitions.push(TransitionInspection2D {
                channel: *id,
                source_node,
                from_state: prev,
                from: state_name(prev),
                to_state: target,
                to: state_name(target),
                progress,
                from_frozen_pose: frozen,
            });
        }
    }

    let active_nodes = g
        .state_metadata
        .iter()
        .zip(&idle_nodes)
        .filter(|(meta, is_idle)| meta.source_id != 0 && !**is_idle)
        .map(|(meta, _)| ActiveNodeInspection2D {
            source_node: meta.source_id,
            kind: meta.node_type.clone(),
        })
        .collect();

    (channels, transitions, active_nodes)
}

fn read_parameters(layout: &ParameterLayout, values: &AnimationParameters) -> Vec<ParameterInspection2D> {
    let mut out = Vec::new();
    for (name, &idx) in parameter_layout_float_names(layout) {
        if let Some(&v) = animation_parameters_floats(values).get(usize::from(idx)) {
            out.push(ParameterInspection2D {
                name: name.clone(),
                kind: AnimationParameterKind::Float,
                value: Value::from_f32(v),
            });
        }
    }
    for (name, &idx) in parameter_layout_bool_names(layout) {
        if let Some(&v) = animation_parameters_bools(values).get(usize::from(idx)) {
            out.push(ParameterInspection2D {
                name: name.clone(),
                kind: AnimationParameterKind::Bool,
                value: Value::Bool(v),
            });
        }
    }
    for (name, &idx) in parameter_layout_int_names(layout) {
        if let Some(&v) = animation_parameters_ints(values).get(usize::from(idx)) {
            out.push(ParameterInspection2D {
                name: name.clone(),
                kind: AnimationParameterKind::Int,
                value: Value::Int(i64::from(v)),
            });
        }
    }
    for (name, &idx) in parameter_layout_trigger_names(layout) {
        if let Some(&v) = animation_parameters_triggers(values).get(usize::from(idx)) {
            out.push(ParameterInspection2D {
                name: name.clone(),
                kind: AnimationParameterKind::Trigger,
                value: Value::Bool(v),
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[cfg(test)]
#[path = "../tests/inspection_skeletal.rs"]
mod tests;
