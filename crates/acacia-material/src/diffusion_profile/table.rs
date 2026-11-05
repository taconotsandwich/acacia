//! The diffusion profiles in use, each in a slot of its own.

use acacia_core::{AssetId, Resource};

use super::{DiffusionProfile, burley_radius};

/// Slots in a [`DiffusionProfileTable`]. A G-buffer pixel carries its slot
/// in 4 bits, and slot 0 stands for no profile.
pub const DIFFUSION_PROFILE_SLOTS: usize = 16;

/// The fraction of the light it scatters that a profile's filter radius
/// keeps.
pub const DIFFUSION_PROFILE_ENERGY: f32 = 0.997;

/// One slot of the table as the shading reads it, from one uniform buffer
/// of [`DIFFUSION_PROFILE_SLOTS`] entries.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuDiffusionProfile {
    /// The scattering distance `d` of red, green and blue, m, and the
    /// radius, m, within which the channel that scatters furthest keeps
    /// [`DIFFUSION_PROFILE_ENERGY`] of its light.
    pub scatter: [f32; 4],
    /// The transmission tint and the index of refraction.
    pub transmission: [f32; 4],
    /// The thickness range's min and max, m, then two zeros.
    pub thickness: [f32; 4],
}

impl From<&DiffusionProfile> for GpuDiffusionProfile {
    fn from(profile: &DiffusionProfile) -> Self {
        let distances = profile.channel_distances();
        let radius = burley_radius(DIFFUSION_PROFILE_ENERGY, distances.max_element());
        Self {
            scatter: distances.extend(radius).to_array(),
            transmission: profile.transmission_tint.extend(profile.ior).to_array(),
            thickness: [
                profile.thickness_range.x,
                profile.thickness_range.y,
                0.0,
                0.0,
            ],
        }
    }
}

/// The diffusion profiles in use, each in a slot that stays its own while
/// it is in the table.
///
/// Slot 0 is no profile and scatters no light; slots 1 to 15 hold one
/// profile asset each. A profile beyond the fifteenth gets slot 0 and a
/// warning.
#[derive(Debug, Default)]
pub struct DiffusionProfileTable {
    /// Slot `i + 1` is entry `i`.
    slots: [Option<(AssetId, DiffusionProfile)>; DIFFUSION_PROFILE_SLOTS - 1],
    /// Profiles that found every slot taken, each warned about once.
    overflowed: Vec<AssetId>,
}

impl Resource for DiffusionProfileTable {}

impl DiffusionProfileTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Put `profile` in the table as the profile of asset `id` and answer
    /// its slot.
    ///
    /// A profile already in the table keeps its slot and takes the new
    /// values, so a reloaded profile stays where it is. With every slot
    /// taken, the profile gets slot 0, with a warning the first time.
    pub fn insert(&mut self, id: AssetId, profile: DiffusionProfile) -> u8 {
        if let Some(index) = self.index_of(id) {
            self.slots[index] = Some((id, profile));
            return slot_number(index);
        }
        if let Some(index) = self.slots.iter().position(Option::is_none) {
            self.slots[index] = Some((id, profile));
            return slot_number(index);
        }
        if !self.overflowed.contains(&id) {
            self.overflowed.push(id);
            tracing::warn!(
                profile = ?id,
                "all {} diffusion profile slots are taken, so this profile scatters no light",
                DIFFUSION_PROFILE_SLOTS - 1
            );
        }
        0
    }

    /// The slot of asset `id`, or 0 when it is not in the table.
    pub fn slot(&self, id: AssetId) -> u8 {
        self.index_of(id).map_or(0, slot_number)
    }

    /// The profile in `slot`, if one is there.
    pub fn profile(&self, slot: u8) -> Option<(AssetId, &DiffusionProfile)> {
        let index = usize::from(slot).checked_sub(1)?;
        let (id, profile) = self.slots.get(index)?.as_ref()?;
        Some((*id, profile))
    }

    /// Take asset `id` out of the table, freeing its slot for the next
    /// profile. Answers whether it was in the table.
    pub fn remove(&mut self, id: AssetId) -> bool {
        self.overflowed.retain(|overflowed| *overflowed != id);
        match self.index_of(id) {
            Some(index) => {
                self.slots[index] = None;
                true
            }
            None => false,
        }
    }

    /// How many profiles hold a slot.
    pub fn len(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every slot as the shading reads it; slot 0 and free slots are zeros.
    pub fn gpu_profiles(&self) -> [GpuDiffusionProfile; DIFFUSION_PROFILE_SLOTS] {
        let mut gpu = [GpuDiffusionProfile::default(); DIFFUSION_PROFILE_SLOTS];
        for (index, entry) in self.slots.iter().enumerate() {
            if let Some((_, profile)) = entry {
                gpu[index + 1] = GpuDiffusionProfile::from(profile);
            }
        }
        gpu
    }

    fn index_of(&self, id: AssetId) -> Option<usize> {
        self.slots
            .iter()
            .position(|entry| entry.as_ref().is_some_and(|(held, _)| *held == id))
    }
}

fn slot_number(index: usize) -> u8 {
    (index + 1) as u8
}

#[cfg(test)]
#[path = "../tests/diffusion_profile/table/mod.rs"]
mod tests;
