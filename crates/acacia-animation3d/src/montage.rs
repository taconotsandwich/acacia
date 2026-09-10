use serde::{Deserialize, Serialize};

use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::clip_source::ClipSource;
use crate::tags::AnimationTag;

// ---------------------------------------------------------------------------
// BlendCurve
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendCurve {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl BlendCurve {
    /// Evaluate the curve at parameter `t` (expected in 0..=1).
    pub fn evaluate(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            BlendCurve::Linear => t,
            BlendCurve::EaseIn => t * t,
            BlendCurve::EaseOut => t * (2.0 - t),
            BlendCurve::EaseInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    -1.0 + (4.0 - 2.0 * t) * t
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// BlendParams
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BlendParams {
    pub duration: f32,
    pub curve: BlendCurve,
}

// ---------------------------------------------------------------------------
// MontageSection
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MontageSection {
    pub name: String,
    pub clip: ClipSource,
    pub clip_start: f32,
    pub clip_end: f32,
    pub next_section: Option<String>,
    pub speed: f32,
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
pub struct Montage {
    pub slot: String,
    pub sections: Vec<MontageSection>,
    pub duration: f32,
    pub blend_in: BlendParams,
    pub blend_out: BlendParams,
    /// How many seconds before the *end* of the last section blend-out begins.
    pub blend_out_trigger: f32,
    pub root_motion: bool,
    pub tags: Vec<AnimationTag>,
}

impl acacia_core::Resource for Montage {}
impl acacia_core::Asset for Montage {
    const TYPE_NAME: &'static str = "acacia.animation3d.montage";
}

pub struct MontageLoader;

impl AssetLoader for MontageLoader {
    type Asset = Montage;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Montage, AssetError> {
        let montage: Montage = crate::asset_codec::decode(bytes)
            .map_err(|err| AssetError::Deserialize(err.to_string()))?;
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

impl Montage {
    /// Find section index by name.
    fn section_index(&self, name: &str) -> Option<u16> {
        self.sections
            .iter()
            .position(|s| s.name == name)
            .map(|i| i as u16)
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
// MontageHandle
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MontageHandle(pub(crate) u64);

impl MontageHandle {
    /// Create a handle from a raw id. Used by the FFI layer.
    pub fn from_raw(id: u64) -> Self {
        Self(id)
    }

    /// Get the raw id. Used by the FFI layer.
    pub fn id(&self) -> u64 {
        self.0
    }
}

// ---------------------------------------------------------------------------
// MontageInstance (per-entity, per-slot runtime state)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MontageInstance {
    pub montage_id: AssetId,
    pub handle: MontageHandle,
    pub current_section: u16,
    pub cursor: f32,
    pub blend_weight: f32,
    pub phase: MontagePhase,
    pub section_links: Vec<Option<u16>>,
    pub speed: f32,
    /// Accumulated time spent in the current blend-in phase.
    pub(crate) blend_elapsed: f32,
}

impl MontageInstance {
    pub fn new(montage: &Montage, handle: MontageHandle, montage_id: AssetId, speed: f32) -> Self {
        let section_links = montage.default_section_links();
        let cursor = montage
            .sections
            .first()
            .map(|s| s.clip_start)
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
            blend_weight: if phase == MontagePhase::BlendIn {
                0.0
            } else {
                1.0
            },
            phase,
            section_links,
            speed,
            blend_elapsed: 0.0,
        }
    }

    /// Advance the montage by `dt`. Handles section transitions and
    /// blend-in / blend-out weight ramping.
    pub fn tick(&mut self, dt: f32, montage: &Montage) {
        if self.phase == MontagePhase::Finished {
            return;
        }

        let section = match montage.sections.get(self.current_section as usize) {
            Some(s) => s,
            None => {
                self.phase = MontagePhase::Finished;
                return;
            }
        };

        // Advance playback cursor.
        let advance = dt * self.speed * section.speed;
        self.cursor += advance;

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
            }
            MontagePhase::Playing => {
                if self.cursor >= section.clip_end {
                    // Try to advance to next section.
                    let next = self
                        .section_links
                        .get(self.current_section as usize)
                        .copied()
                        .flatten();
                    if let Some(next_idx) = next {
                        self.current_section = next_idx;
                        let next_section = &montage.sections[next_idx as usize];
                        self.cursor = next_section.clip_start;
                    } else {
                        // No next section — start blend out or finish.
                        self.begin_blend_out(montage);
                    }
                } else {
                    // Check blend-out trigger on the last section.
                    let is_last_section = self
                        .section_links
                        .get(self.current_section as usize)
                        .copied()
                        .flatten()
                        .is_none();
                    if is_last_section {
                        let remaining = section.clip_end - self.cursor;
                        if remaining <= montage.blend_out_trigger {
                            self.begin_blend_out(montage);
                        }
                    }
                }
            }
            MontagePhase::BlendOut => {
                let blend_dur = montage.blend_out.duration;
                if blend_dur > 0.0 {
                    self.blend_elapsed += dt;
                    let raw_t = (self.blend_elapsed / blend_dur).min(1.0);
                    self.blend_weight = 1.0 - montage.blend_out.curve.evaluate(raw_t);
                    if raw_t >= 1.0 {
                        self.blend_weight = 0.0;
                        self.phase = MontagePhase::Finished;
                    }
                } else {
                    self.blend_weight = 0.0;
                    self.phase = MontagePhase::Finished;
                }
            }
            MontagePhase::Finished => {}
        }
    }

    /// Jump to a named section immediately.
    pub fn jump_to_section(&mut self, montage: &Montage, section_name: &str) {
        if let Some(idx) = montage.section_index(section_name) {
            self.current_section = idx;
            self.cursor = montage.sections[idx as usize].clip_start;
        }
    }

    /// Relink section graph: when `from` section finishes, play `to` next.
    pub fn set_next_section(&mut self, montage: &Montage, from: &str, to: &str) {
        if let (Some(from_idx), Some(to_idx)) =
            (montage.section_index(from), montage.section_index(to))
            && let Some(link) = self.section_links.get_mut(from_idx as usize)
        {
            *link = Some(to_idx);
        }
    }

    /// Begin blend-out.
    pub fn stop(&mut self) {
        if self.phase != MontagePhase::Finished && self.phase != MontagePhase::BlendOut {
            self.phase = MontagePhase::BlendOut;
            self.blend_elapsed = 0.0;
        }
    }

    pub fn is_finished(&self) -> bool {
        self.phase == MontagePhase::Finished
    }

    fn begin_blend_out(&mut self, montage: &Montage) {
        if montage.blend_out.duration > 0.0 {
            self.phase = MontagePhase::BlendOut;
            self.blend_elapsed = 0.0;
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
