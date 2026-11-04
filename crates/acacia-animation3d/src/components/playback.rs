//! Montage playback requests and their ownership: which playback holds a slot,
//! what each has left in the pose and which result a query by handle sees.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_core::playback::{
    PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStatus,
    PlaybackStop, PlaybackTable,
};
use serde::{Deserialize, Serialize};

use super::Animator3D;
use crate::graph::eval::ActiveMontageSample;
use crate::montage::{
    Montage, MontageInstance, MontagePlayOptions, MontageSectionError, SlotReplacement,
};

/// How many fading montages one slot keeps; the oldest beyond this is cut.
pub const MAX_OUTGOING_MONTAGES_PER_SLOT: usize = 4;

/// A montage that lost its slot, or played to its end, and is fading out. It
/// only contributes to the pose: no request can reach it except an immediate stop.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutgoingMontage {
    pub slot: String,
    pub instance: MontageInstance,
}

/// A montage asset as an advancing playback finds it.
pub enum MontageAssetState {
    Ready(Arc<Montage>),
    /// Still loading: the playback waits, without advancing or contributing.
    Loading,
    /// Failed, missing or never identifiable: the playback ends as `TargetLost`.
    Lost,
}

impl Animator3D {
    /// Reserve a handle for a request that applies later. Script commands are
    /// deferred, and a script needs the handle at once.
    pub fn issue_playback(&self) -> PlaybackHandle {
        self.playbacks.issue()
    }

    /// Start a montage on its declared slot. The options say what happens to
    /// a playback already on that slot; the returned handle answers queries
    /// whether or not this one was accepted.
    pub fn play_montage(
        &mut self,
        montage: &Montage,
        montage_id: AssetId,
        options: MontagePlayOptions,
    ) -> PlaybackHandle {
        let handle = self.playbacks.issue();
        self.play_montage_as(handle, montage, montage_id, options);
        handle
    }

    /// [`Self::play_montage`] for a handle from [`Self::issue_playback`].
    pub fn play_montage_as(
        &mut self,
        handle: PlaybackHandle,
        montage: &Montage,
        montage_id: AssetId,
        options: MontagePlayOptions,
    ) {
        if !self.playbacks.begin(handle, options.owner) {
            return;
        }
        let occupied = self.montage_instances.contains_key(&montage.slot);
        if montage.sections.is_empty()
            || (occupied && options.replacement == SlotReplacement::Reject)
        {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return;
        }
        if let Some(previous) = self.montage_instances.remove(&montage.slot) {
            self.playbacks
                .finish(previous.handle, PlaybackResult::Interrupted);
            match options.replacement {
                SlotReplacement::BlendOut => self.push_outgoing(montage.slot.clone(), previous),
                SlotReplacement::Reject | SlotReplacement::Cut => self
                    .playbacks
                    .set_contribution(previous.handle, PlaybackContribution::None),
            }
        }
        let mut instance = MontageInstance::new(montage, handle, montage_id, options.speed);
        instance.on_owner_exit = options.on_owner_exit;
        self.montage_instances
            .insert(montage.slot.clone(), instance);
        self.playbacks
            .set_contribution(handle, PlaybackContribution::Active);
        self.touch_playback();
    }

    /// Record a request that could not apply, such as one whose asset went away
    /// while it was queued.
    pub fn reject_playback(&mut self, handle: PlaybackHandle, owner: PlaybackOwner) {
        if self.playbacks.begin(handle, owner) {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
        }
    }

    /// The result and remaining pose contribution of a playback.
    /// Every playback this animator remembers.
    pub fn playbacks(&self) -> &PlaybackTable {
        &self.playbacks
    }

    pub fn playback_status(&self, handle: PlaybackHandle) -> PlaybackStatus {
        self.playbacks.state(handle)
    }

    /// Stop a playback. The result of one still running becomes `Cancelled`; a
    /// playback that already ended keeps its result, and an immediate stop only
    /// removes what it still contributes.
    pub fn stop_playback(&mut self, handle: PlaybackHandle, stop: PlaybackStop) {
        if let Some(slot) = self.slot_of(handle) {
            let Some(instance) = self.montage_instances.remove(&slot) else {
                return;
            };
            self.playbacks.finish(handle, PlaybackResult::Cancelled);
            match stop {
                PlaybackStop::BlendOut => self.push_outgoing(slot, instance),
                PlaybackStop::Immediate => self
                    .playbacks
                    .set_contribution(handle, PlaybackContribution::None),
            }
            self.touch_playback();
        } else if !self.stop_channel_playback(handle) && stop == PlaybackStop::Immediate {
            let before = self.outgoing_montages.len();
            self.outgoing_montages
                .retain(|outgoing| outgoing.instance.handle != handle);
            if self.outgoing_montages.len() != before {
                self.playbacks
                    .set_contribution(handle, PlaybackContribution::None);
                self.touch_playback();
            }
        }
    }

    /// Give up a handle and reclaim its result. A running playback keeps playing.
    pub fn release_playback(&mut self, handle: PlaybackHandle) {
        self.playbacks.release(handle);
    }

    /// The owner's execution ended: stop what it still plays the way each
    /// playback asked, withdraw its parameter overrides and reclaim its results.
    pub fn release_owner(&mut self, owner: PlaybackOwner) {
        if owner == PlaybackOwner::NONE {
            return;
        }
        let owned: Vec<_> = self.playbacks.active_owned_by(owner).collect();
        for handle in owned {
            let stop = self
                .montage_instances
                .values()
                .find(|instance| instance.handle == handle)
                .map(|instance| instance.on_owner_exit);
            self.stop_playback(handle, stop.unwrap_or_default());
        }
        self.release_owned_parameters(owner);
        self.playbacks.release_owner(owner);
    }

    /// Jump to a named section of the slot's active montage. The playback stays
    /// `Active` and its blend continues. Results and fades cannot be revived.
    pub fn montage_jump_to_section(
        &mut self,
        handle: PlaybackHandle,
        montage: &Montage,
        section: &str,
    ) -> Result<(), MontageSectionError> {
        let instance = self.active_instance_mut(handle)?;
        instance
            .jump_to_section(montage, section)
            .then_some(())
            .ok_or(MontageSectionError::UnknownSection)
    }

    /// Relink the section graph so that when `from` finishes, `to` plays next.
    pub fn montage_set_next_section(
        &mut self,
        handle: PlaybackHandle,
        montage: &Montage,
        from: &str,
        to: &str,
    ) -> Result<(), MontageSectionError> {
        let instance = self.active_instance_mut(handle)?;
        instance
            .set_next_section(montage, from, to)
            .then_some(())
            .ok_or(MontageSectionError::UnknownSection)
    }

    /// The asset of a playback that still holds its slot.
    pub fn active_montage_id(&self, handle: PlaybackHandle) -> Option<AssetId> {
        self.montage_instances
            .values()
            .find(|instance| instance.handle == handle)
            .map(|instance| instance.montage_id)
    }

    /// Returns `true` if a playback holds the given slot. A fade does not.
    pub fn is_montage_active(&self, slot: &str) -> bool {
        self.montage_instances.contains_key(slot)
    }

    /// Montages fading out, oldest first.
    pub fn outgoing_montages(&self) -> &[OutgoingMontage] {
        &self.outgoing_montages
    }

    /// Advance every montage by `dt` and collect what each slot blends this
    /// update. A playback that reaches its end gives up its slot here, and
    /// ended playbacks are recorded in slot order so results replay exactly.
    pub(crate) fn advance_montages(
        &mut self,
        dt: f32,
        asset: impl Fn(AssetId) -> MontageAssetState,
        samples: &mut HashMap<String, Vec<ActiveMontageSample>>,
        ended: &mut Vec<(String, PlaybackResult)>,
    ) {
        let table = &mut self.playbacks;
        self.outgoing_montages.retain_mut(|outgoing| {
            let instance = &mut outgoing.instance;
            let montage = match asset(instance.montage_id) {
                MontageAssetState::Ready(montage) => montage,
                MontageAssetState::Loading => return true,
                MontageAssetState::Lost => {
                    table.set_contribution(instance.handle, PlaybackContribution::None);
                    return false;
                }
            };
            let sample = advance_instance(instance, dt, &montage);
            let Some(sample) = sample else {
                table.set_contribution(instance.handle, PlaybackContribution::None);
                return false;
            };
            push_sample(samples, &outgoing.slot, sample);
            true
        });

        ended.clear();
        for (slot, instance) in &mut self.montage_instances {
            let montage = match asset(instance.montage_id) {
                MontageAssetState::Ready(montage) => montage,
                MontageAssetState::Loading => continue,
                MontageAssetState::Lost => {
                    ended.push((slot.clone(), PlaybackResult::TargetLost));
                    continue;
                }
            };
            if montage
                .sections
                .get(instance.current_section as usize)
                .is_none()
            {
                ended.push((slot.clone(), PlaybackResult::TargetLost));
                continue;
            }
            if let Some(sample) = advance_instance(instance, dt, &montage) {
                push_sample(samples, slot, sample);
            }
            if instance.has_ended() {
                ended.push((slot.clone(), PlaybackResult::Completed));
            }
        }
        ended.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        for (slot, result) in ended.drain(..) {
            let Some(instance) = self.montage_instances.remove(&slot) else {
                continue;
            };
            let handle = instance.handle;
            self.playbacks.finish(handle, result);
            if result == PlaybackResult::Completed && !instance.is_finished() {
                self.push_outgoing(slot, instance);
            } else {
                self.playbacks
                    .set_contribution(handle, PlaybackContribution::None);
            }
        }
    }

    fn push_outgoing(&mut self, slot: String, mut instance: MontageInstance) {
        instance.stop();
        let handle = instance.handle;
        self.playbacks
            .set_contribution(handle, PlaybackContribution::Outgoing);
        let fading = self
            .outgoing_montages
            .iter()
            .filter(|outgoing| outgoing.slot == slot)
            .count();
        if fading >= MAX_OUTGOING_MONTAGES_PER_SLOT {
            let oldest = self
                .outgoing_montages
                .iter()
                .position(|outgoing| outgoing.slot == slot);
            if let Some(oldest) = oldest {
                let dropped = self.outgoing_montages.remove(oldest);
                self.playbacks
                    .set_contribution(dropped.instance.handle, PlaybackContribution::None);
            }
        }
        self.outgoing_montages
            .push(OutgoingMontage { slot, instance });
    }

    fn slot_of(&self, handle: PlaybackHandle) -> Option<String> {
        self.montage_instances
            .iter()
            .find(|(_, instance)| instance.handle == handle)
            .map(|(slot, _)| slot.clone())
    }

    fn active_instance_mut(
        &mut self,
        handle: PlaybackHandle,
    ) -> Result<&mut MontageInstance, MontageSectionError> {
        self.montage_instances
            .values_mut()
            .find(|instance| instance.handle == handle)
            .ok_or(MontageSectionError::NotActive)
    }

    /// An animator with nothing left to advance must still evaluate once after
    /// a request changes what its pose shows.
    pub(super) fn touch_playback(&mut self) {
        self.playback_revision = self.playback_revision.wrapping_add(1).max(1);
    }
}

/// Tick one instance and describe its pose, unless it just finished.
fn advance_instance(
    instance: &mut MontageInstance,
    dt: f32,
    montage: &Montage,
) -> Option<ActiveMontageSample> {
    let previous_cursor = instance.cursor;
    let left_section = instance.tick(dt, montage);
    if instance.is_finished() {
        return None;
    }
    let section = montage.sections.get(instance.current_section as usize)?;
    Some(ActiveMontageSample {
        handle: instance.handle,
        montage_id: instance.montage_id,
        section: instance.current_section,
        left_section,
        clip: section.clip,
        previous_cursor: if left_section.is_none() {
            previous_cursor
        } else {
            section.entry_cursor(instance.speed)
        },
        cursor: instance.cursor,
        weight: instance.blend_weight,
        root_motion: montage.root_motion,
    })
}

fn push_sample(
    samples: &mut HashMap<String, Vec<ActiveMontageSample>>,
    slot: &str,
    sample: ActiveMontageSample,
) {
    if let Some(slot_samples) = samples.get_mut(slot) {
        slot_samples.push(sample);
    } else {
        samples.insert(slot.to_owned(), vec![sample]);
    }
}

#[cfg(test)]
#[path = "../tests/components/playback.rs"]
mod tests;
