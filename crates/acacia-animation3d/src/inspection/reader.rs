//! Reads one animator into the form an inspector shows.

use acacia_core::AssetId;
use acacia_core::engine::ToScript;
use acacia_core::playback::{PlaybackContribution, PlaybackEntry, PlaybackHandle, PlaybackPhase, PlaybackRow};
use acacia_loader::AssetServer;
use acacia_value::Value;

use super::{
    ActiveNode, AnimatorBlending, AnimatorInspection, AnimatorPoseGraph, ChannelInspection, ClipContribution,
    MontageContribution, OutgoingContribution, ParameterInspection, TransitionInspection,
};
use crate::components::Animator3D;
use crate::debug::{AnimatorDebugSnapshot, PlaybackChannelDebug, TransitionDebug};
use crate::graph::eval::{ChannelCommand, ChannelPlayback};
use crate::graph::node::{AnimationGraph3D, GraphNode, State};
use crate::montage::{Montage3D, MontageInstance, MontagePhase};
use acacia_animation_core::engine::{
    animation_parameters_bools, animation_parameters_floats, animation_parameters_ints, animation_parameters_triggers,
    animation_parameters_vec3s, parameter_layout_bool_names, parameter_layout_float_names, parameter_layout_int_names,
    parameter_layout_trigger_names, parameter_layout_vec3_names,
};
use acacia_animation_core::{AnimationParameterKind, AnimationParameters, ParameterLayout};

impl AnimatorInspection {
    /// Read `animator`. `previous` is its reading from the frame before, which
    /// supplies what the animator no longer holds about a playback and shows
    /// what changed.
    pub(crate) fn read(
        animator: &Animator3D,
        snapshot: Option<&AnimatorDebugSnapshot>,
        server: Option<&AssetServer>,
        previous: Option<&AnimatorInspection>,
    ) -> Self {
        let graph = animator.graph_instance.graph.get();
        let reader = PlaybackReader {
            animator,
            graph: graph.as_deref(),
            snapshot,
            server,
            previous,
        };
        let mut playbacks: Vec<PlaybackRow> = animator.playbacks().entries().map(|entry| reader.row(entry)).collect();
        if let Some(previous) = previous {
            playbacks.extend(animator.playbacks().reclaimed_since(&previous.playbacks));
        }
        Self {
            graph: animator.graph_instance.graph_id(),
            graph_revision: graph.as_deref().and_then(|graph| graph.revision().ok()),
            blending: reader.blending(&playbacks),
            pose_graph: reader.pose_graph(),
            playbacks,
        }
    }
}

/// What a playback shows, apart from what the table holds about it.
struct Shown {
    asset: Option<AssetId>,
    source_node: Option<u32>,
    time: Option<f32>,
    progress: Option<f32>,
    phase: PlaybackPhase,
}

struct PlaybackReader<'a> {
    animator: &'a Animator3D,
    graph: Option<&'a AnimationGraph3D>,
    snapshot: Option<&'a AnimatorDebugSnapshot>,
    server: Option<&'a AssetServer>,
    previous: Option<&'a AnimatorInspection>,
}

impl<'a> PlaybackReader<'a> {
    fn row(&self, entry: PlaybackEntry) -> PlaybackRow {
        let shown = self
            .montage_shown(entry.handle)
            .or_else(|| self.channel_shown(entry.handle))
            .unwrap_or_else(|| {
                let phase = if entry.result.is_terminal() {
                    PlaybackPhase::Ended
                } else {
                    PlaybackPhase::Queued
                };
                self.last_shown(entry.handle, phase)
            });
        PlaybackRow {
            handle: entry.handle,
            owner: entry.owner,
            asset: shown.asset,
            source_node: shown.source_node,
            time: shown.time,
            progress: shown.progress,
            phase: shown.phase,
            result: entry.result,
            contribution: entry.contribution,
        }
    }

    /// What the previous reading saw of a playback the animator no longer
    /// describes, now in `phase`.
    fn last_shown(&self, handle: PlaybackHandle, phase: PlaybackPhase) -> Shown {
        let before = self
            .previous
            .and_then(|previous| previous.playbacks.iter().find(|row| row.handle == handle));
        Shown {
            asset: before.and_then(|row| row.asset),
            source_node: before.and_then(|row| row.source_node),
            time: before.and_then(|row| row.time),
            progress: before.and_then(|row| row.progress),
            phase,
        }
    }

    fn montage_instance(&self, handle: PlaybackHandle) -> Option<&'a MontageInstance> {
        let animator = self.animator;
        animator
            .montage_instances()
            .values()
            .find(|instance| instance.handle == handle)
            .or_else(|| {
                animator
                    .outgoing_montages()
                    .iter()
                    .map(|outgoing| &outgoing.instance)
                    .find(|instance| instance.handle == handle)
            })
    }

    fn montage_shown(&self, handle: PlaybackHandle) -> Option<Shown> {
        let instance = self.montage_instance(handle)?;
        Some(Shown {
            asset: Some(instance.montage_id),
            source_node: None,
            time: Some(instance.cursor),
            progress: self.section_progress(instance),
            phase: match instance.phase {
                MontagePhase::BlendIn => PlaybackPhase::BlendIn,
                MontagePhase::Playing => PlaybackPhase::Playing,
                MontagePhase::BlendOut => PlaybackPhase::BlendOut,
                MontagePhase::Finished => PlaybackPhase::Ended,
            },
        })
    }

    /// How far through its current section a montage is.
    fn section_progress(&self, instance: &MontageInstance) -> Option<f32> {
        let montage = self.server?.get_handle::<Montage3D>(instance.montage_id)?.get()?;
        let section = montage.sections.get(usize::from(instance.current_section))?;
        let length = section.clip_end - section.clip_start;
        (length > 0.0).then(|| ((instance.cursor - section.clip_start) / length).clamp(0.0, 1.0))
    }

    fn channel_shown(&self, handle: PlaybackHandle) -> Option<Shown> {
        let channels = &self.animator.graph_instance.runtime.playback_channels;
        channels.iter().find_map(|(id, channel)| {
            if let Some(active) = channel.active.filter(|active| active.handle == handle) {
                return Some(self.active_shown(*id, active));
            }
            if channel.outgoing.contains(&handle) {
                return Some(self.last_shown(handle, PlaybackPhase::BlendOut));
            }
            let queued = channel
                .commands
                .iter()
                .find_map(|command| match command {
                    ChannelCommand::PlayNow {
                        handle: queued, state, ..
                    }
                    | ChannelCommand::Then {
                        handle: queued, state, ..
                    } if *queued == handle => Some(*state),
                    _ => None,
                })
                .or_else(|| {
                    let follow = channel.follow_on_index(handle)?;
                    Some(channel.follow_ons[follow].state)
                })?;
            let (asset, source_node) = self.state_source(*id, queued);
            Some(Shown {
                asset,
                source_node,
                time: None,
                progress: None,
                phase: PlaybackPhase::Queued,
            })
        })
    }

    fn active_shown(&self, channel: u32, active: ChannelPlayback) -> Shown {
        let (asset, source_node) = self.state_source(channel, active.state);
        let debug = self.channel_debug(channel);
        let entering = debug
            .and_then(|debug| debug.transition.as_ref())
            .filter(|transition| transition.target == active.state);
        let normalized = match (entering, debug) {
            (Some(transition), _) => transition.target_normalized_time,
            (None, Some(debug)) if debug.state == active.state => debug.normalized_time,
            _ => None,
        };
        Shown {
            asset,
            source_node,
            time: asset.and_then(|asset| self.clip_time(asset)),
            progress: normalized.map(pass_progress),
            phase: if active.ended {
                PlaybackPhase::Holding
            } else if entering.is_some() {
                PlaybackPhase::BlendIn
            } else {
                PlaybackPhase::Playing
            },
        }
    }

    /// The asset a channel's state plays and the node that shows it: the clip
    /// when its pose is one clip, else the graph.
    fn state_source(&self, channel: u32, state: u16) -> (Option<AssetId>, Option<u32>) {
        let Some((index, states)) = self.channel_node(channel) else {
            return (None, None);
        };
        let graph_id = self.animator.graph_instance.graph_id();
        let Some(pose) = states
            .get(usize::from(state))
            .and_then(|state| state.pose)
            .map(usize::from)
        else {
            return (Some(graph_id), self.node_source(index));
        };
        let asset = match self.graph.and_then(|graph| graph.nodes.get(pose)) {
            Some(GraphNode::SampleClip { clip, .. }) => clip.clip_id,
            _ => graph_id,
        };
        (Some(asset), self.node_source(pose))
    }

    fn channel_node(&self, channel: u32) -> Option<(usize, &'a [State])> {
        self.graph?
            .nodes
            .iter()
            .enumerate()
            .find_map(|(index, node)| match node {
                GraphNode::PlaybackChannel { id, states, .. } if *id == channel => Some((index, states.as_slice())),
                _ => None,
            })
    }

    fn channel_debug(&self, channel: u32) -> Option<&'a PlaybackChannelDebug> {
        let (index, _) = self.channel_node(channel)?;
        self.snapshot?
            .playback_channels
            .iter()
            .find(|debug| usize::from(debug.node) == index)
    }

    /// The graph's own id of the node at `index`. Graphs not compiled from a
    /// descriptor have none.
    fn node_source(&self, index: usize) -> Option<u32> {
        let metadata = self.graph?.state_metadata.get(index)?;
        (metadata.source_id != 0).then_some(metadata.source_id)
    }

    /// The cursor of the heaviest sample of `clip` in the latest evaluation.
    fn clip_time(&self, clip: AssetId) -> Option<f32> {
        self.snapshot?
            .clips
            .iter()
            .filter(|sample| sample.clip_id == clip)
            .max_by(|a, b| a.weight.total_cmp(&b.weight))
            .map(|sample| sample.cursor)
    }

    fn blending(&self, playbacks: &[PlaybackRow]) -> AnimatorBlending {
        let mut montages: Vec<MontageContribution> = self
            .animator
            .montage_instances()
            .iter()
            .map(|(slot, instance)| MontageContribution {
                slot: slot.clone(),
                handle: instance.handle,
                montage: instance.montage_id,
                weight: instance.blend_weight,
            })
            .collect();
        montages.sort_by(|a, b| a.slot.cmp(&b.slot));
        AnimatorBlending {
            clips: self.snapshot.map_or_else(Vec::new, |snapshot| {
                snapshot
                    .clips
                    .iter()
                    .map(|sample| ClipContribution {
                        clip: sample.clip_id,
                        time: sample.cursor,
                        weight: sample.weight,
                    })
                    .collect()
            }),
            montages,
            outgoing: playbacks
                .iter()
                .filter(|row| row.contribution == PlaybackContribution::Outgoing)
                .map(|row| OutgoingContribution {
                    handle: row.handle,
                    asset: row.asset,
                    weight: self.montage_instance(row.handle).map(|instance| instance.blend_weight),
                })
                .collect(),
            transitions: self.transitions(),
        }
    }

    fn transitions(&self) -> Vec<TransitionInspection> {
        let (Some(graph), Some(snapshot)) = (self.graph, self.snapshot) else {
            return Vec::new();
        };
        snapshot
            .playback_channels
            .iter()
            .filter_map(|debug| {
                let transition = debug.transition.as_ref()?;
                let index = usize::from(debug.node);
                let GraphNode::PlaybackChannel { id, states, .. } = graph.nodes.get(index)? else {
                    return None;
                };
                Some(TransitionInspection {
                    channel: *id,
                    source_node: self.node_source(index),
                    from_state: debug.state,
                    from: state_name(states, debug.state),
                    to_state: transition.target,
                    to: state_name(states, transition.target),
                    progress: transition.progress,
                    from_frozen_pose: transition.frozen,
                    interrupted: self.interrupted(*id, debug.state, transition),
                })
            })
            .collect()
    }

    /// A transition that replaces a running one starts from a copy of the pose
    /// that one showed, leaving the state it was entering. A state restarting
    /// itself does too, so only one seen cutting a transition short counts.
    fn interrupted(&self, channel: u32, from: u16, transition: &TransitionDebug) -> bool {
        if !transition.frozen {
            return false;
        }
        if from != transition.target {
            return true;
        }
        self.previous
            .and_then(|previous| {
                previous
                    .blending
                    .transitions
                    .iter()
                    .find(|before| before.channel == channel)
            })
            .is_some_and(|before| {
                before.interrupted
                    || before.from_state != from
                    || before.to_state != transition.target
                    || transition.progress < before.progress
            })
    }

    fn pose_graph(&self) -> AnimatorPoseGraph {
        let animator = self.animator;
        let values = self
            .snapshot
            .map_or(&animator.parameters, |snapshot| &snapshot.parameters);
        AnimatorPoseGraph {
            active_nodes: self.active_nodes(),
            channels: self.channels(),
            parameters: parameter_values(&animator.parameter_layout, values),
            speed: animator.speed,
            lod_level: animator.lod_level,
        }
    }

    /// Every node with an id, less those of states the channels above them did
    /// not run.
    fn active_nodes(&self) -> Vec<ActiveNode> {
        let (Some(graph), Some(snapshot)) = (self.graph, self.snapshot) else {
            return Vec::new();
        };
        let mut idle = vec![false; graph.nodes.len()];
        for (index, node) in graph.nodes.iter().enumerate() {
            let GraphNode::PlaybackChannel { states, .. } = node else {
                continue;
            };
            let debug = snapshot
                .playback_channels
                .iter()
                .find(|debug| usize::from(debug.node) == index);
            for (state_index, state) in states.iter().enumerate() {
                if debug.is_some_and(|debug| channel_runs(debug, state_index)) {
                    continue;
                }
                for node in state.nodes.clone() {
                    idle[usize::from(node)] = true;
                }
            }
        }
        graph
            .state_metadata
            .iter()
            .zip(&idle)
            .filter(|(metadata, idle)| metadata.source_id != 0 && !**idle)
            .map(|(metadata, _)| ActiveNode {
                source_node: metadata.source_id,
                kind: metadata.node_type.clone(),
            })
            .collect()
    }

    fn channels(&self) -> Vec<ChannelInspection> {
        let (Some(graph), Some(snapshot)) = (self.graph, self.snapshot) else {
            return Vec::new();
        };
        snapshot
            .playback_channels
            .iter()
            .filter_map(|debug| {
                let index = usize::from(debug.node);
                let GraphNode::PlaybackChannel { id, states, .. } = graph.nodes.get(index)? else {
                    return None;
                };
                Some(ChannelInspection {
                    channel: *id,
                    source_node: self.node_source(index),
                    state: debug.state,
                    state_name: state_name(states, debug.state),
                    states: states.iter().map(|state| state.name.clone()).collect(),
                    normalized_time: debug.normalized_time,
                })
            })
            .collect()
    }
}

/// A normalized time counts passes in its integer part; a clip that plays once
/// stops at exactly 1.
fn pass_progress(normalized: f32) -> f32 {
    if normalized > 1.0 {
        normalized.fract()
    } else {
        normalized.max(0.0)
    }
}

/// Whether the state's nodes ran: a frozen pose stands in for the state a
/// transition leaves, which has stopped.
fn channel_runs(debug: &PlaybackChannelDebug, state: usize) -> bool {
    let (target, frozen) = debug.transition.as_ref().map_or((None, false), |transition| {
        (Some(usize::from(transition.target)), transition.frozen)
    });
    target == Some(state) || (usize::from(debug.state) == state && !frozen)
}

fn state_name(states: &[State], state: u16) -> String {
    states
        .get(usize::from(state))
        .map_or_else(String::new, |state| state.name.clone())
}

fn parameter_values(layout: &ParameterLayout, values: &AnimationParameters) -> Vec<ParameterInspection> {
    fn read<T: Copy>(
        out: &mut Vec<ParameterInspection>,
        names: &std::collections::HashMap<String, u16>,
        values: &[T],
        kind: AnimationParameterKind,
        value: impl Fn(T) -> Value,
    ) {
        for (name, index) in names {
            if let Some(found) = values.get(usize::from(*index)) {
                out.push(ParameterInspection {
                    name: name.clone(),
                    kind,
                    value: value(*found),
                });
            }
        }
    }
    let mut out = Vec::new();
    read(
        &mut out,
        parameter_layout_float_names(layout),
        animation_parameters_floats(values),
        AnimationParameterKind::Float,
        Value::from_f32,
    );
    read(
        &mut out,
        parameter_layout_bool_names(layout),
        animation_parameters_bools(values),
        AnimationParameterKind::Bool,
        Value::Bool,
    );
    read(
        &mut out,
        parameter_layout_int_names(layout),
        animation_parameters_ints(values),
        AnimationParameterKind::Int,
        |v| Value::Int(i64::from(v)),
    );
    read(
        &mut out,
        parameter_layout_trigger_names(layout),
        animation_parameters_triggers(values),
        AnimationParameterKind::Trigger,
        Value::Bool,
    );
    read(
        &mut out,
        parameter_layout_vec3_names(layout),
        animation_parameters_vec3s(values),
        AnimationParameterKind::Vec3,
        |v: glam::Vec3| Value::Vec3(v.to_script()),
    );
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
