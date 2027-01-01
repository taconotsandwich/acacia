use serde::{Deserialize, Serialize};

use acacia_core::AssetId;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStop};
use acacia_curve::Ease;
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::clip_source::AnimationClipSource;
use acacia_animation_core::{AnimationTag, SlotReplacement};

#[path = "montage/source.rs"]
mod source;
pub use source::{InvalidMontage, MontageDescriptor, MontageEventDescriptor, MontageSectionDescriptor, MontageSource};

// ---------------------------------------------------------------------------
// BlendParams
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BlendParams {
    pub duration: f32,
    pub curve: Ease,
}

// ---------------------------------------------------------------------------
// MontageSection3D
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MontageSection3D {
    pub name: String,
    pub(crate) clip: AnimationClipSource,
    pub(crate) clip_start: f32,
    pub(crate) clip_end: f32,
    pub(crate) next_section: Option<String>,
    pub(crate) speed: f32,
    /// Events on this section. Times count clip seconds from `clip_start`, so an
    /// event stays with its section however the sections are retimed or relinked.
    pub(crate) tags: Vec<AnimationTag>,
}

// ---------------------------------------------------------------------------
// MontagePhase
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MontagePhase {
    BlendIn,
    Playing,
    BlendOut,
    Finished,
}

// ---------------------------------------------------------------------------
// Montage (asset)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Montage3D {
    pub(crate) slot: String,
    pub(crate) sections: Vec<MontageSection3D>,
    pub(crate) duration: f32,
    pub(crate) blend_in: BlendParams,
    pub(crate) blend_out: BlendParams,
    /// How many seconds before the *end* of the last section blend-out begins.
    pub(crate) blend_out_trigger: f32,
    pub(crate) root_motion: bool,
    pub(crate) interruption: MontageInterruption,
}

impl acacia_core::Resource for Montage3D {}
impl acacia_core::Asset for Montage3D {
    const TYPE_NAME: &'static str = "acacia.animation3d.montage";
}

pub struct Montage3DLoader;

impl AssetLoader for Montage3DLoader {
    type Asset = Montage3D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Montage3D, AssetError> {
        let montage: Montage3D =
            crate::asset_codec::decode(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))?;
        for section in &montage.sections {
            for asset in section.clip.dependencies() {
                if asset != AssetId::NIL {
                    ctx.add_dependency(asset);
                }
            }
        }
        Ok(montage)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

impl MontageSection3D {
    /// Where playback at `speed` enters this section: the end when it runs
    /// backwards.
    pub(crate) fn entry_cursor(&self, speed: f32) -> f32 {
        if speed * self.speed < 0.0 {
            self.clip_end
        } else {
            self.clip_start
        }
    }
}

impl Montage3D {
    /// Find section index by name.
    fn section_index(&self, name: &str) -> Option<u16> {
        self.sections.iter().position(|s| s.name == name).map(|i| i as u16)
    }

    /// Build the default section link table from each section's `next_section`.
    fn default_section_links(&self) -> Vec<Option<u16>> {
        self.sections
            .iter()
            .map(|s| s.next_section.as_ref().and_then(|n| self.section_index(n)))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Playback requests
// ---------------------------------------------------------------------------

/// How a montage leaves and takes a slot unless its caller says otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MontageInterruption {
    /// What this montage does to the playback already holding its slot.
    pub replacement: SlotReplacement,
    /// How this montage leaves the pose when its owner is released.
    pub on_owner_exit: PlaybackStop,
}

impl Default for MontageInterruption {
    fn default() -> Self {
        Self {
            replacement: SlotReplacement::BlendOut,
            on_owner_exit: PlaybackStop::BlendOut,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MontagePlayOptions {
    pub speed: f32,
    pub owner: PlaybackOwner,
    pub replacement: SlotReplacement,
    /// How this playback leaves the pose when its owner is released.
    pub on_owner_exit: PlaybackStop,
}

impl MontagePlayOptions {
    /// Normal speed and no owner, under the caller's replacement policy.
    pub fn new(replacement: SlotReplacement) -> Self {
        Self {
            speed: 1.0,
            owner: PlaybackOwner::NONE,
            replacement,
            on_owner_exit: PlaybackStop::BlendOut,
        }
    }

    /// Normal speed and no owner, under the policy authored on the montage.
    pub fn authored(montage: &Montage3D) -> Self {
        Self {
            on_owner_exit: montage.interruption.on_owner_exit,
            ..Self::new(montage.interruption.replacement)
        }
    }
}

// ---------------------------------------------------------------------------
// MontageInstance (per-entity, per-slot runtime state)
// ---------------------------------------------------------------------------

/// A section a link left during one tick, and the stretch of it the tick covered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionExit {
    pub section: u16,
    pub from: f32,
    pub to: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MontageInstance {
    pub montage_id: AssetId,
    pub handle: PlaybackHandle,
    pub current_section: u16,
    pub cursor: f32,
    pub blend_weight: f32,
    pub phase: MontagePhase,
    pub section_links: Vec<Option<u16>>,
    pub speed: f32,
    pub on_owner_exit: PlaybackStop,
    /// Accumulated time spent in the current blend phase.
    pub(crate) blend_elapsed: f32,
    /// The weight the current blend-out started from.
    pub(crate) blend_out_from: f32,
}

impl MontageInstance {
    pub fn new(montage: &Montage3D, handle: PlaybackHandle, montage_id: AssetId, speed: f32) -> Self {
        let section_links = montage.default_section_links();
        let cursor = montage
            .sections
            .first()
            .map(|section| section.entry_cursor(speed))
            .unwrap_or(0.0);
        let phase = if montage.blend_in.duration > 0.0 {
            MontagePhase::BlendIn
        } else {
            MontagePhase::Playing
        };
        Self {
            montage_id,
            handle,
            current_section: 0,
            cursor,
            blend_weight: if phase == MontagePhase::BlendIn { 0.0 } else { 1.0 },
            phase,
            section_links,
            speed,
            on_owner_exit: PlaybackStop::BlendOut,
            blend_elapsed: 0.0,
            blend_out_from: 1.0,
        }
    }

    /// Advance the montage by `dt`. Handles section transitions and
    /// blend-in / blend-out weight ramping. Sections end in the direction the
    /// cursor travels, during a blend-in too. Returns the section a link left.
    pub fn tick(&mut self, dt: f32, montage: &Montage3D) -> Option<SectionExit> {
        if self.phase == MontagePhase::Finished {
            return None;
        }

        let section = match montage.sections.get(self.current_section as usize) {
            Some(s) => s,
            None => {
                self.phase = MontagePhase::Finished;
                return None;
            }
        };

        // Advance playback cursor.
        let rate = self.speed * section.speed;
        let from = self.cursor;
        self.cursor += dt * rate;

        match self.phase {
            MontagePhase::BlendIn => {
                let blend_dur = montage.blend_in.duration;
                if blend_dur > 0.0 {
                    self.blend_elapsed += dt;
                    let raw_t = (self.blend_elapsed / blend_dur).min(1.0);
                    self.blend_weight = montage.blend_in.curve.evaluate(raw_t);
                    if raw_t >= 1.0 {
                        self.blend_weight = 1.0;
                        self.phase = MontagePhase::Playing;
                        self.blend_elapsed = 0.0;
                    }
                } else {
                    self.blend_weight = 1.0;
                    self.phase = MontagePhase::Playing;
                }
                self.follow_sections(montage, section, rate, from)
            }
            MontagePhase::Playing => self.follow_sections(montage, section, rate, from),
            MontagePhase::BlendOut => {
                self.cursor = self.cursor.clamp(section.clip_start, section.clip_end);
                let blend_dur = montage.blend_out.duration;
                if blend_dur > 0.0 {
                    self.blend_elapsed += dt;
                    let raw_t = (self.blend_elapsed / blend_dur).min(1.0);
                    self.blend_weight = self.blend_out_from * (1.0 - montage.blend_out.curve.evaluate(raw_t));
                    if raw_t >= 1.0 {
                        self.blend_weight = 0.0;
                        self.phase = MontagePhase::Finished;
                    }
                } else {
                    self.blend_weight = 0.0;
                    self.phase = MontagePhase::Finished;
                }
                None
            }
            MontagePhase::Finished => None,
        }
    }

    /// Jump to a named section immediately. The blend in progress and the
    /// playback's result are unaffected. False when the section does not exist.
    pub fn jump_to_section(&mut self, montage: &Montage3D, section_name: &str) -> bool {
        let Some(idx) = montage.section_index(section_name) else {
            return false;
        };
        let section = &montage.sections[idx as usize];
        self.current_section = idx;
        self.cursor = section.entry_cursor(self.speed);
        true
    }

    /// Relink section graph: when `from` section finishes, play `to` next.
    /// False when either section does not exist.
    pub fn set_next_section(&mut self, montage: &Montage3D, from: &str, to: &str) -> bool {
        let (Some(from_idx), Some(to_idx)) = (montage.section_index(from), montage.section_index(to)) else {
            return false;
        };
        let Some(link) = self.section_links.get_mut(from_idx as usize) else {
            return false;
        };
        *link = Some(to_idx);
        true
    }

    /// Begin blend-out from the current weight, so stopping during a blend-in
    /// never jumps to full weight first.
    pub fn stop(&mut self) {
        if self.phase != MontagePhase::Finished && self.phase != MontagePhase::BlendOut {
            self.phase = MontagePhase::BlendOut;
            self.blend_elapsed = 0.0;
            self.blend_out_from = self.blend_weight;
        }
    }

    pub fn is_finished(&self) -> bool {
        self.phase == MontagePhase::Finished
    }

    /// True once the montage has played to its end: its pose may still be
    /// fading, but it no longer holds its slot.
    pub(crate) fn has_ended(&self) -> bool {
        matches!(self.phase, MontagePhase::BlendOut | MontagePhase::Finished)
    }

    fn follow_sections(
        &mut self,
        montage: &Montage3D,
        section: &MontageSection3D,
        rate: f32,
        from: f32,
    ) -> Option<SectionExit> {
        let reverse = rate < 0.0;
        let ended = if reverse {
            self.cursor <= section.clip_start
        } else {
            self.cursor >= section.clip_end
        };
        let next = self.section_links.get(self.current_section as usize).copied().flatten();
        match next {
            Some(next_idx) if ended => {
                let Some(next_section) = montage.sections.get(next_idx as usize) else {
                    self.current_section = next_idx;
                    self.blend_weight = 0.0;
                    self.phase = MontagePhase::Finished;
                    return None;
                };
                let left = self.current_section;
                self.current_section = next_idx;
                self.cursor = next_section.entry_cursor(self.speed);
                return Some(SectionExit {
                    section: left,
                    from,
                    to: if reverse { section.clip_start } else { section.clip_end },
                });
            }
            Some(_) => {}
            None if ended => self.begin_blend_out(montage),
            None => {
                let remaining = if reverse {
                    self.cursor - section.clip_start
                } else {
                    section.clip_end - self.cursor
                };
                if remaining <= montage.blend_out_trigger {
                    self.begin_blend_out(montage);
                }
            }
        }
        None
    }

    fn begin_blend_out(&mut self, montage: &Montage3D) {
        if montage.blend_out.duration > 0.0 {
            self.phase = MontagePhase::BlendOut;
            self.blend_elapsed = 0.0;
            self.blend_out_from = self.blend_weight;
        } else {
            self.blend_weight = 0.0;
            self.phase = MontagePhase::Finished;
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/montage/mod.rs"]
mod tests;
