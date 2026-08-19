use serde::{Deserialize, Serialize};

use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};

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
    pub clip_id: AssetId,
    pub clip_start: f32,
    pub clip_end: f32,
    pub next_section: Option<String>,
    pub speed: f32,
}

// ---------------------------------------------------------------------------
// MontagePhase
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
            if section.clip_id != AssetId::NIL {
                ctx.add_dependency(section.clip_id);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

#[derive(Debug, Clone)]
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
    blend_elapsed: f32,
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
        {
            if let Some(link) = self.section_links.get_mut(from_idx as usize) {
                *link = Some(to_idx);
            }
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
mod tests {
    use super::*;

    fn clip_id() -> AssetId {
        AssetId::NIL
    }

    fn montage_id() -> AssetId {
        AssetId::NIL
    }

    fn test_montage(blend_in_dur: f32, blend_out_dur: f32) -> Montage {
        Montage {
            slot: "UpperBody".to_string(),
            sections: vec![
                MontageSection {
                    name: "WindUp".to_string(),
                    clip_id: clip_id(),
                    clip_start: 0.0,
                    clip_end: 1.0,
                    next_section: Some("Strike".to_string()),
                    speed: 1.0,
                },
                MontageSection {
                    name: "Strike".to_string(),
                    clip_id: clip_id(),
                    clip_start: 1.0,
                    clip_end: 2.0,
                    next_section: Some("Recover".to_string()),
                    speed: 1.0,
                },
                MontageSection {
                    name: "Recover".to_string(),
                    clip_id: clip_id(),
                    clip_start: 2.0,
                    clip_end: 3.0,
                    next_section: None,
                    speed: 1.0,
                },
            ],
            duration: 3.0,
            blend_in: BlendParams {
                duration: blend_in_dur,
                curve: BlendCurve::Linear,
            },
            blend_out: BlendParams {
                duration: blend_out_dur,
                curve: BlendCurve::Linear,
            },
            blend_out_trigger: 0.5,
            root_motion: false,
            tags: vec![],
        }
    }

    #[test]
    fn test_montage_blend_in() {
        let montage = test_montage(0.5, 0.0);
        let handle = MontageHandle(1);
        let mut inst = MontageInstance::new(&montage, handle, montage_id(), 1.0);

        assert_eq!(inst.phase, MontagePhase::BlendIn);
        assert_eq!(inst.blend_weight, 0.0);

        // Tick half the blend-in duration.
        inst.tick(0.25, &montage);
        assert_eq!(inst.phase, MontagePhase::BlendIn);
        assert!(
            (inst.blend_weight - 0.5).abs() < 1e-5,
            "weight={}",
            inst.blend_weight
        );

        // Tick the other half.
        inst.tick(0.25, &montage);
        assert_eq!(inst.phase, MontagePhase::Playing);
        assert!((inst.blend_weight - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_montage_section_transition() {
        let montage = test_montage(0.0, 0.0);
        let handle = MontageHandle(2);
        let mut inst = MontageInstance::new(&montage, handle, montage_id(), 1.0);

        assert_eq!(inst.phase, MontagePhase::Playing);
        assert_eq!(inst.current_section, 0);

        // Advance past the first section (clip_end = 1.0).
        inst.tick(1.1, &montage);
        assert_eq!(inst.current_section, 1, "should advance to Strike");
        assert!(
            (inst.cursor - 1.0).abs() < 1e-5,
            "cursor should reset to section clip_start"
        );

        // Advance past the second section.
        inst.tick(1.1, &montage);
        assert_eq!(inst.current_section, 2, "should advance to Recover");
    }

    #[test]
    fn test_montage_combo_relink() {
        let montage = test_montage(0.0, 0.0);
        let handle = MontageHandle(3);
        let mut inst = MontageInstance::new(&montage, handle, montage_id(), 1.0);

        // Default: WindUp -> Strike -> Recover.
        // Relink Strike to loop back to WindUp.
        inst.set_next_section(&montage, "Strike", "WindUp");

        // Advance through WindUp.
        inst.tick(1.1, &montage);
        assert_eq!(inst.current_section, 1); // Strike

        // Advance through Strike — should go to WindUp now, not Recover.
        inst.tick(1.1, &montage);
        assert_eq!(inst.current_section, 0, "should loop back to WindUp");
    }

    #[test]
    fn test_montage_stop_blend_out() {
        let montage = test_montage(0.0, 0.4);
        let handle = MontageHandle(4);
        let mut inst = MontageInstance::new(&montage, handle, montage_id(), 1.0);

        assert_eq!(inst.phase, MontagePhase::Playing);
        assert!((inst.blend_weight - 1.0).abs() < 1e-5);

        inst.stop();
        assert_eq!(inst.phase, MontagePhase::BlendOut);

        // Tick half the blend-out.
        inst.tick(0.2, &montage);
        assert_eq!(inst.phase, MontagePhase::BlendOut);
        assert!(
            (inst.blend_weight - 0.5).abs() < 1e-5,
            "weight={}, expected ~0.5",
            inst.blend_weight
        );

        // Tick the rest.
        inst.tick(0.2, &montage);
        assert_eq!(inst.phase, MontagePhase::Finished);
        assert!((inst.blend_weight - 0.0).abs() < 1e-5);
    }

    #[test]
    fn test_blend_curve_evaluate() {
        // Linear
        assert!((BlendCurve::Linear.evaluate(0.0) - 0.0).abs() < 1e-5);
        assert!((BlendCurve::Linear.evaluate(0.5) - 0.5).abs() < 1e-5);
        assert!((BlendCurve::Linear.evaluate(1.0) - 1.0).abs() < 1e-5);

        // EaseIn: t^2
        assert!((BlendCurve::EaseIn.evaluate(0.0) - 0.0).abs() < 1e-5);
        assert!((BlendCurve::EaseIn.evaluate(0.5) - 0.25).abs() < 1e-5);
        assert!((BlendCurve::EaseIn.evaluate(1.0) - 1.0).abs() < 1e-5);

        // EaseOut: t*(2-t)
        assert!((BlendCurve::EaseOut.evaluate(0.0) - 0.0).abs() < 1e-5);
        assert!((BlendCurve::EaseOut.evaluate(0.5) - 0.75).abs() < 1e-5);
        assert!((BlendCurve::EaseOut.evaluate(1.0) - 1.0).abs() < 1e-5);

        // EaseInOut
        assert!((BlendCurve::EaseInOut.evaluate(0.0) - 0.0).abs() < 1e-5);
        assert!((BlendCurve::EaseInOut.evaluate(0.25) - 0.125).abs() < 1e-5);
        assert!((BlendCurve::EaseInOut.evaluate(0.5) - 0.5).abs() < 1e-5);
        assert!((BlendCurve::EaseInOut.evaluate(0.75) - 0.875).abs() < 1e-5);
        assert!((BlendCurve::EaseInOut.evaluate(1.0) - 1.0).abs() < 1e-5);

        // Clamping
        assert!((BlendCurve::Linear.evaluate(-1.0) - 0.0).abs() < 1e-5);
        assert!((BlendCurve::Linear.evaluate(2.0) - 1.0).abs() < 1e-5);
    }
}
