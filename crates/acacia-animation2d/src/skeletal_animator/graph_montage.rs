//! Graph binding, parameters, owned parameter overrides, state playback
//! channels, and montage playback methods on [`Animator2D`].

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_animation_core::engine::{
    animation_bool_name, animation_float_name, animation_int_name, animation_state_target, animation_trigger_name,
    check_play_state, check_seek_state, remap_parameters,
};
use acacia_animation_core::{
    AnimationBool, AnimationFade, AnimationFloat, AnimationInt, AnimationParameterName, AnimationPlayError,
    AnimationRestart, AnimationSeekEvents, AnimationSlot, AnimationState, AnimationSync, AnimationTrigger,
    AnimatorParameterLayout, FollowOnOptions, MontageSectionError, ParameterLayout, PlayStateOptions, SlotReplacement,
    StateTarget,
};
use acacia_core::playback::{
    PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStop, PlaybackTable,
};
use acacia_core::{AssetId, AssetRef, AssetState};
use acacia_loader::{AssetServer, Handle};
use acacia_value::Value;

use crate::engine;
use crate::graph::channel::{ChannelCommand2D, PlayChannel2D, PlaybackOutcome2D, StateSeek2D};
use crate::graph::eval::{ActiveMontageSample2D, CHANNEL_TARGET_OFFSET, write_u16};
use crate::graph::hot_reload::transfer_state_2d;
use crate::graph::node::{AnimationGraph2D, GraphNode2D, PLAYBACK_CHANNEL_NO_TARGET_2D};
use crate::montage::{
    MAX_OUTGOING_MONTAGES_PER_SLOT, Montage2D, MontageAssetState2D, MontageInstance2D, MontagePlayOptions2D,
    OutgoingMontage2D,
};

use super::component::Animator2D;

impl Animator2D {
    // --- Graph binding & hot-reload ----------------------------------------

    /// The 2D animation graph bound to this animator, or nil when unbound.
    pub fn graph_instance(&self) -> AssetRef<AnimationGraph2D> {
        AssetRef::new(self.graph_instance.graph_id())
    }

    pub(crate) fn is_graph_pending(&self, server: &AssetServer) -> bool {
        self.last_synced_graph.is_none()
            && self.graph_instance.graph_id() != AssetId::NIL
            && asset_can_arrive(&self.graph_instance.graph, server)
    }

    pub(crate) fn set_graph_handle(&mut self, graph: Handle<AnimationGraph2D>) {
        if self.graph_instance.graph_id() != graph.id() {
            self.lose_play_channels();
            self.last_synced_graph = None;
            self.pose_dirty = true;
        }
        self.graph_instance.set_graph(graph);
    }

    pub(crate) fn is_synced_to(&self, graph: &Arc<AnimationGraph2D>) -> bool {
        self.last_synced_graph
            .as_ref()
            .is_some_and(|synced| Arc::ptr_eq(synced, graph))
            && self.graph_instance.state.len() == graph.state_size as usize
            && self.parameter_layout == graph.parameter_layout
    }

    pub(crate) fn sync_to_graph(&mut self, graph: &Arc<AnimationGraph2D>) {
        if let Some(previous) = self.last_synced_graph.take()
            && !Arc::ptr_eq(&previous, graph)
        {
            let transferred = transfer_state_2d(&self.graph_instance, &previous, graph);
            let old = std::mem::replace(&mut self.graph_instance, transferred);
            self.lose_dropped_playbacks(&old.runtime.playback_channels);
        } else {
            self.graph_instance.ensure_state_size(graph.state_size);
            init_channel_targets(&mut self.graph_instance.state, &graph.nodes);
        }
        self.last_synced_graph = Some(Arc::clone(graph));
        if self.parameter_layout != graph.parameter_layout {
            self.parameters = remap_parameters(&self.parameter_layout, &self.parameters, &graph.parameter_layout);
            self.parameter_layout = AnimatorParameterLayout::new(graph.parameter_layout.clone());
        }
        self.pose_dirty = true;
    }

    pub(crate) fn reset_graph_state(&mut self) {
        self.lose_play_channels();
        self.graph_instance.state.clear();
        self.graph_instance.runtime.clear();
        self.last_synced_graph = None;
        self.pose_dirty = true;
    }

    pub(crate) fn parameter_layout(&self) -> &ParameterLayout {
        &self.parameter_layout
    }

    // --- Parameters --------------------------------------------------------

    pub fn set_float(&mut self, parameter: &AnimationFloat, value: f32) -> bool {
        engine::check_animator_2d_set_float(self, animation_float_name(parameter), value)
            .map(|checked| engine::apply_animator_2d_set_float(self, checked))
            .is_ok()
    }

    pub fn set_bool(&mut self, parameter: &AnimationBool, value: bool) -> bool {
        engine::check_animator_2d_set_bool(self, animation_bool_name(parameter), value)
            .map(|checked| engine::apply_animator_2d_set_bool(self, checked))
            .is_ok()
    }

    pub fn set_int(&mut self, parameter: &AnimationInt, value: i32) -> bool {
        engine::check_animator_2d_set_int(self, animation_int_name(parameter), value)
            .map(|checked| engine::apply_animator_2d_set_int(self, checked))
            .is_ok()
    }

    pub fn trigger(&mut self, parameter: &AnimationTrigger) -> bool {
        engine::check_animator_2d_set_trigger(self, animation_trigger_name(parameter))
            .map(|checked| engine::apply_animator_2d_set_trigger(self, checked))
            .is_ok()
    }

    pub fn get_float(&self, parameter: &AnimationFloat) -> Option<f32> {
        self.float_named(animation_float_name(parameter))
    }

    pub fn get_bool(&self, parameter: &AnimationBool) -> Option<bool> {
        self.bool_named(animation_bool_name(parameter))
    }

    pub fn get_int(&self, parameter: &AnimationInt) -> Option<i32> {
        self.int_named(animation_int_name(parameter))
    }

    pub fn set_owned_float(&mut self, owner: PlaybackOwner, parameter: &AnimationFloat, value: f32) -> bool {
        self.set_owned_parameter(owner, parameter.name(), Value::from_f32(value))
    }

    pub fn set_owned_bool(&mut self, owner: PlaybackOwner, parameter: &AnimationBool, value: bool) -> bool {
        self.set_owned_parameter(owner, parameter.name(), Value::Bool(value))
    }

    pub fn set_owned_int(&mut self, owner: PlaybackOwner, parameter: &AnimationInt, value: i32) -> bool {
        self.set_owned_parameter(owner, parameter.name(), Value::Int(i64::from(value)))
    }

    pub(crate) fn float_named(&self, name: AnimationParameterName) -> Option<f32> {
        let index = self.parameter_layout.float_index(name)?;
        Some(self.parameters.float(index))
    }

    pub(crate) fn bool_named(&self, name: AnimationParameterName) -> Option<bool> {
        let index = self.parameter_layout.bool_index(name)?;
        Some(self.parameters.bool_val(index))
    }

    pub(crate) fn int_named(&self, name: AnimationParameterName) -> Option<i32> {
        let index = self.parameter_layout.int_index(name)?;
        Some(self.parameters.int(index))
    }

    pub(crate) fn set_owned_parameter(&mut self, owner: PlaybackOwner, name: &str, value: Value) -> bool {
        let ok = acacia_animation_core::engine::set_owned_parameter(
            &mut self.parameter_overrides,
            &mut self.parameters,
            &self.parameter_layout,
            owner,
            name,
            value,
        );
        if ok {
            self.pose_dirty = true;
        }
        ok
    }

    pub(crate) fn release_owned_parameters(&mut self, owner: PlaybackOwner) {
        acacia_animation_core::engine::release_owned_parameters(
            &mut self.parameter_overrides,
            &mut self.parameters,
            &self.parameter_layout,
            owner,
        );
    }

    // --- State playback channels -------------------------------------------

    /// Ask a state's channel to show it. The channel applies the request in its
    /// next evaluation; the handle is valid at once and reads the outcome.
    /// Nothing is queued when it fails, which a fade that is negative or not
    /// finite does.
    pub fn play_state(
        &mut self,
        state: &AnimationState,
        fade: AnimationFade,
        restart: AnimationRestart,
        sync: AnimationSync,
        owner: PlaybackOwner,
    ) -> Result<PlaybackHandle, AnimationPlayError> {
        let options = check_play_state(fade, restart, sync, owner)?;
        Ok(self.play_state_target(animation_state_target(state), options))
    }

    pub fn seek_state(&mut self, state: &AnimationState, normalized_time: f32, events: AnimationSeekEvents) -> bool {
        check_seek_state(normalized_time)
            .map(|normalized| self.seek_state_target(animation_state_target(state), normalized, events))
            .is_ok()
    }

    pub(crate) fn play_state_target(&mut self, target: StateTarget, options: PlayStateOptions) -> PlaybackHandle {
        let handle = self.playbacks.issue();
        self.play_state_as(handle, target, options);
        handle
    }

    pub(crate) fn play_state_as(&mut self, handle: PlaybackHandle, target: StateTarget, options: PlayStateOptions) {
        if !self.playbacks.begin(handle, options.owner) {
            return;
        }
        if !options.is_valid() {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return;
        }
        let channel = self
            .graph_instance
            .runtime
            .playback_channels
            .entry(target.channel)
            .or_default();
        let playbacks = &mut self.playbacks;
        channel.commands.retain(|command| match command {
            ChannelCommand2D::PlayNow { handle, .. } => {
                playbacks.finish(*handle, PlaybackResult::Interrupted);
                false
            }
            ChannelCommand2D::Then { handle, .. } => {
                playbacks.finish(*handle, PlaybackResult::Cancelled);
                false
            }
            ChannelCommand2D::Stop { .. } => true,
        });
        channel.commands.push(ChannelCommand2D::PlayNow {
            handle,
            state: target.state,
            options,
        });
        self.touch_playback();
    }

    pub(crate) fn then_state(
        &mut self,
        predecessor: PlaybackHandle,
        target: StateTarget,
        options: FollowOnOptions,
    ) -> PlaybackHandle {
        let handle = self.playbacks.issue();
        self.then_state_as(handle, predecessor, target, options);
        handle
    }

    pub(crate) fn then_state_as(
        &mut self,
        handle: PlaybackHandle,
        predecessor: PlaybackHandle,
        target: StateTarget,
        options: FollowOnOptions,
    ) {
        if !self.playbacks.begin(handle, self.playbacks.owner(predecessor)) {
            return;
        }
        let channel = self
            .graph_instance
            .runtime
            .playback_channels
            .get_mut(&target.channel)
            .filter(|ch| options.is_valid() && ch.holds(predecessor) && ch.has_follow_on_room());
        let Some(channel) = channel else {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return;
        };
        channel.commands.push(ChannelCommand2D::Then {
            predecessor,
            handle,
            state: target.state,
            options,
        });
        self.touch_playback();
    }

    pub(crate) fn seek_state_target(&mut self, target: StateTarget, normalized: f32, events: AnimationSeekEvents) {
        if !normalized.is_finite() {
            return;
        }
        self.graph_instance
            .runtime
            .playback_channels
            .entry(target.channel)
            .or_default()
            .seek = Some(StateSeek2D {
            state: target.state,
            normalized,
            events,
        });
        self.touch_playback();
    }

    pub(crate) fn stop_channel_playback(&mut self, handle: PlaybackHandle) -> bool {
        let channels = &mut self.graph_instance.runtime.playback_channels;
        let Some(channel) = channels.values_mut().find(|ch| ch.holds(handle)) else {
            return false;
        };
        if channel.commands.iter().any(|cmd| cmd.started() == Some(handle)) {
            let playbacks = &mut self.playbacks;
            let mut cut = false;
            channel.commands.retain(|cmd| {
                let Some(started) = cmd.started() else {
                    return true;
                };
                cut |= started == handle;
                if cut {
                    playbacks.finish(started, PlaybackResult::Cancelled);
                }
                !cut
            });
        } else if !channel
            .commands
            .iter()
            .any(|cmd| matches!(cmd, ChannelCommand2D::Stop { handle: queued } if *queued == handle))
        {
            channel.commands.push(ChannelCommand2D::Stop { handle });
        }
        self.touch_playback();
        true
    }

    pub(crate) fn settle_play_channels(&mut self, nodes: &[GraphNode2D]) {
        let runtime = &mut self.graph_instance.runtime;
        if runtime.playback_channels.is_empty() && runtime.playback_outcomes.is_empty() {
            return;
        }
        for outcome in runtime.playback_outcomes.drain(..) {
            match outcome {
                PlaybackOutcome2D::Finished(handle, result) => {
                    self.playbacks.finish(handle, result);
                }
                PlaybackOutcome2D::Contribution(handle, contribution) => {
                    self.playbacks.set_contribution(handle, contribution);
                }
            }
        }
        let playbacks = &mut self.playbacks;
        runtime.playback_channels.retain(|channel_id, channel| {
            let known = nodes
                .iter()
                .any(|node| matches!(node, GraphNode2D::PlaybackChannel { id, .. } if id == channel_id));
            if !known {
                end_channel(channel, PlaybackResult::Rejected, playbacks);
            }
            known
        });
    }

    pub(crate) fn lose_play_channels(&mut self) {
        let channels = std::mem::take(&mut self.graph_instance.runtime.playback_channels);
        for channel in channels.values() {
            end_channel(channel, PlaybackResult::TargetLost, &mut self.playbacks);
        }
    }

    pub(crate) fn lose_dropped_playbacks(&mut self, old: &HashMap<u32, PlayChannel2D>) {
        let kept: HashSet<PlaybackHandle> = self
            .graph_instance
            .runtime
            .playback_channels
            .values()
            .flat_map(PlayChannel2D::handles)
            .collect();
        for channel in old.values() {
            for handle in channel.handles().filter(|h| !kept.contains(h)) {
                end_playback(handle, PlaybackResult::TargetLost, &mut self.playbacks);
            }
        }
    }

    // --- Montages ----------------------------------------------------------

    pub(crate) fn play_loaded_montage(
        &mut self,
        montage: &Montage2D,
        montage_id: AssetId,
        options: MontagePlayOptions2D,
    ) -> PlaybackHandle {
        let handle = self.playbacks.issue();
        self.play_montage_as(handle, montage, montage_id, options);
        handle
    }

    pub(crate) fn play_montage_as(
        &mut self,
        handle: PlaybackHandle,
        montage: &Montage2D,
        montage_id: AssetId,
        options: MontagePlayOptions2D,
    ) {
        if !self.playbacks.begin(handle, options.owner) {
            return;
        }
        let slot = montage.slot_name();
        let occupied = self.montage_instances.contains_key(slot);
        if montage.sections().is_empty() || (occupied && options.replacement == SlotReplacement::Reject) {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return;
        }
        if let Some(previous) = self.montage_instances.remove(slot) {
            self.playbacks.finish(previous.handle, PlaybackResult::Interrupted);
            match options.replacement {
                SlotReplacement::BlendOut => self.push_outgoing_montage(slot.to_owned(), previous),
                SlotReplacement::Reject | SlotReplacement::Cut => self
                    .playbacks
                    .set_contribution(previous.handle, PlaybackContribution::None),
            }
        }
        let mut instance = MontageInstance2D::new(montage, handle, montage_id, options.speed);
        instance.on_owner_exit = options.on_owner_exit;
        self.montage_instances.insert(slot.to_owned(), instance);
        self.playbacks.set_contribution(handle, PlaybackContribution::Active);
        self.touch_playback();
    }

    pub fn is_montage_active(&self, slot: &AnimationSlot) -> bool {
        self.holds_montage_slot(&slot.name)
    }

    pub(crate) fn holds_montage_slot(&self, slot: &str) -> bool {
        self.montage_instances.contains_key(slot)
    }

    pub(crate) fn active_montage_id(&self, handle: PlaybackHandle) -> Option<AssetId> {
        self.montage_instances
            .values()
            .find(|inst| inst.handle == handle)
            .map(|inst| inst.montage_id)
    }

    pub(crate) fn jump_loaded_montage_to_section(
        &mut self,
        handle: PlaybackHandle,
        montage: &Montage2D,
        section: &str,
    ) -> Result<(), MontageSectionError> {
        let instance = self
            .montage_instances
            .values_mut()
            .find(|inst| inst.handle == handle)
            .ok_or(MontageSectionError::NotActive)?;
        instance
            .jump_to_section(montage, section)
            .then_some(())
            .ok_or(MontageSectionError::UnknownSection)?;
        self.touch_playback();
        Ok(())
    }

    pub(crate) fn montage_set_next_section(
        &mut self,
        handle: PlaybackHandle,
        montage: &Montage2D,
        from: &str,
        to: &str,
    ) -> Result<(), MontageSectionError> {
        let instance = self
            .montage_instances
            .values_mut()
            .find(|inst| inst.handle == handle)
            .ok_or(MontageSectionError::NotActive)?;
        instance
            .set_next_section(montage, from, to)
            .then_some(())
            .ok_or(MontageSectionError::UnknownSection)?;
        self.touch_playback();
        Ok(())
    }

    pub(crate) fn stop_montage_playback(&mut self, handle: PlaybackHandle, stop: PlaybackStop) -> bool {
        let slot = self
            .montage_instances
            .iter()
            .find(|(_, inst)| inst.handle == handle)
            .map(|(s, _)| s.clone());
        if let Some(slot) = slot {
            if let Some(instance) = self.montage_instances.remove(&slot) {
                self.playbacks.finish(handle, PlaybackResult::Cancelled);
                match stop {
                    PlaybackStop::BlendOut => self.push_outgoing_montage(slot, instance),
                    PlaybackStop::Immediate => self.playbacks.set_contribution(handle, PlaybackContribution::None),
                }
                self.touch_playback();
            }
            return true;
        }
        if stop == PlaybackStop::Immediate {
            let before = self.outgoing_montages.len();
            self.outgoing_montages.retain(|o| o.instance.handle != handle);
            if self.outgoing_montages.len() != before {
                self.playbacks.set_contribution(handle, PlaybackContribution::None);
                self.touch_playback();
                return true;
            }
        }
        false
    }

    pub(crate) fn advance_montages(
        &mut self,
        dt: f32,
        asset: impl Fn(AssetId) -> MontageAssetState2D,
        samples: &mut HashMap<String, Vec<ActiveMontageSample2D>>,
    ) {
        let table = &mut self.playbacks;
        self.outgoing_montages.retain_mut(|outgoing| {
            let inst = &mut outgoing.instance;
            let montage = match asset(inst.montage_id) {
                MontageAssetState2D::Ready(m) => m,
                MontageAssetState2D::Loading => return true,
                MontageAssetState2D::Lost => {
                    table.set_contribution(inst.handle, PlaybackContribution::None);
                    return false;
                }
            };
            let Some(sample) = advance_montage_instance(inst, dt, &montage) else {
                table.set_contribution(inst.handle, PlaybackContribution::None);
                return false;
            };
            samples.entry(outgoing.slot.clone()).or_default().push(sample);
            true
        });

        let mut ended: Vec<(String, PlaybackResult)> = Vec::new();
        for (slot, inst) in &mut self.montage_instances {
            let montage = match asset(inst.montage_id) {
                MontageAssetState2D::Ready(m) => m,
                MontageAssetState2D::Loading => continue,
                MontageAssetState2D::Lost => {
                    ended.push((slot.clone(), PlaybackResult::TargetLost));
                    continue;
                }
            };
            if montage.sections().get(usize::from(inst.current_section)).is_none() {
                ended.push((slot.clone(), PlaybackResult::TargetLost));
                continue;
            }
            if let Some(sample) = advance_montage_instance(inst, dt, &montage) {
                samples.entry(slot.clone()).or_default().push(sample);
            }
            if montage.sections().get(usize::from(inst.current_section)).is_none() {
                ended.push((slot.clone(), PlaybackResult::TargetLost));
            } else if inst.has_ended() {
                ended.push((slot.clone(), PlaybackResult::Completed));
            }
        }
        ended.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        for (slot, result) in ended {
            let Some(inst) = self.montage_instances.remove(&slot) else {
                continue;
            };
            let handle = inst.handle;
            self.playbacks.finish(handle, result);
            if result == PlaybackResult::Completed && !inst.is_finished() {
                self.push_outgoing_montage(slot, inst);
            } else {
                self.playbacks.set_contribution(handle, PlaybackContribution::None);
            }
        }
    }

    fn push_outgoing_montage(&mut self, slot: String, mut instance: MontageInstance2D) {
        instance.stop();
        let handle = instance.handle;
        self.playbacks.set_contribution(handle, PlaybackContribution::Outgoing);
        let fading = self.outgoing_montages.iter().filter(|o| o.slot == slot).count();
        if fading >= MAX_OUTGOING_MONTAGES_PER_SLOT
            && let Some(oldest) = self.outgoing_montages.iter().position(|o| o.slot == slot)
        {
            let dropped = self.outgoing_montages.remove(oldest);
            self.playbacks
                .set_contribution(dropped.instance.handle, PlaybackContribution::None);
        }
        self.outgoing_montages.push(OutgoingMontage2D { slot, instance });
    }

    pub(crate) fn touch_playback(&mut self) {
        self.playback_revision = self.playback_revision.wrapping_add(1).max(1);
        self.pose_dirty = true;
    }
}

fn init_channel_targets(state: &mut [u8], nodes: &[GraphNode2D]) {
    for node in nodes {
        if let GraphNode2D::PlaybackChannel { state_offset, .. } = node {
            write_u16(
                state,
                *state_offset + CHANNEL_TARGET_OFFSET,
                PLAYBACK_CHANNEL_NO_TARGET_2D,
            );
        }
    }
}

fn advance_montage_instance(
    instance: &mut MontageInstance2D,
    dt: f32,
    montage: &Montage2D,
) -> Option<ActiveMontageSample2D> {
    let previous_cursor = instance.cursor;
    let left_section = instance.tick(dt, montage);
    if instance.is_finished() {
        return None;
    }
    let section = montage.sections().get(usize::from(instance.current_section))?;
    Some(ActiveMontageSample2D {
        handle: instance.handle,
        montage_id: instance.montage_id,
        section: instance.current_section,
        left_section,
        clip_id: section.clip(),
        previous_cursor: if left_section.is_none() {
            previous_cursor
        } else {
            section.entry_cursor(instance.speed)
        },
        cursor: instance.cursor,
        weight: instance.blend_weight,
    })
}

fn end_channel(channel: &PlayChannel2D, result: PlaybackResult, playbacks: &mut PlaybackTable) {
    for handle in channel.handles() {
        end_playback(handle, result, playbacks);
    }
}

fn end_playback(handle: PlaybackHandle, result: PlaybackResult, playbacks: &mut PlaybackTable) {
    playbacks.finish(handle, result);
    playbacks.set_contribution(handle, PlaybackContribution::None);
}

fn asset_can_arrive<T: acacia_core::Asset>(handle: &Handle<T>, server: &AssetServer) -> bool {
    match handle.state() {
        AssetState::Missing | AssetState::Failed => false,
        AssetState::NotLoaded => server.has_catalog_entry(handle.id()) || server.get_handle::<T>(handle.id()).is_some(),
        _ => true,
    }
}
