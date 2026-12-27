//! 2D skeletal animation montages (`Montage2D`): sectioned one-shot clips played
//! over named `MontageSlot` nodes with `Ease` blend-in/blend-out, section links,
//! `SlotReplacement` policies, and bounded outgoing fade stacks.

use std::collections::HashSet;
use std::sync::Arc;

use acacia_animation_core::engine::{animation_tag_end_time, animation_tag_start_time};
use acacia_animation_core::{AnimationTag, SlotReplacement};
use acacia_binary::typed_payload;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStop};
use acacia_core::{Asset, AssetId, Resource};
use acacia_curve::Ease;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

mod source;
pub use source::{
    InvalidMontage2D, Montage2DDescriptor, Montage2DEventDescriptor, Montage2DSectionDescriptor, Montage2DSource,
};

/// Maximum fading montages kept per slot; the oldest beyond this is cut.
pub const MAX_OUTGOING_MONTAGES_PER_SLOT: usize = 4;
/// Maximum sections allowed in a [`Montage2D`].
pub const MAX_MONTAGE_SECTIONS_2D: usize = 256;
/// Maximum event tags allowed on one [`MontageSection2D`].
pub const MAX_MONTAGE_SECTION_TAGS_2D: usize = 1_024;

/// Blend duration and easing curve for montage blend-in or blend-out.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlendParams2D {
    pub duration: f32,
    pub curve: Ease,
}

impl Default for BlendParams2D {
    fn default() -> Self {
        Self {
            duration: 0.0,
            curve: Ease::Linear,
        }
    }
}

/// One authored section inside a [`Montage2D`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MontageSection2D {
    pub name: String,
    pub(crate) clip: AssetId,
    pub(crate) clip_start: f32,
    pub(crate) clip_end: f32,
    pub(crate) next_section: Option<String>,
    pub(crate) speed: f32,
    /// Events on this section, measured in clip seconds from `clip_start`.
    pub(crate) tags: Vec<AnimationTag>,
}

impl MontageSection2D {
    /// Entry cursor in clip seconds when entering this section at `speed`.
    pub(crate) fn entry_cursor(&self, speed: f32) -> f32 {
        if speed * self.speed < 0.0 {
            self.clip_end
        } else {
            self.clip_start
        }
    }

    pub fn clip(&self) -> AssetId {
        self.clip
    }

    pub fn clip_start(&self) -> f32 {
        self.clip_start
    }

    pub fn clip_end(&self) -> f32 {
        self.clip_end
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn tags(&self) -> &[AnimationTag] {
        &self.tags
    }
}

/// Runtime lifecycle phase of a [`MontageInstance2D`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MontagePhase2D {
    BlendIn,
    Playing,
    BlendOut,
    Finished,
}

/// How a montage replaces an existing slot holder and leaves when its owner exits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MontageInterruption2D {
    pub replacement: SlotReplacement,
    pub on_owner_exit: PlaybackStop,
}

impl Default for MontageInterruption2D {
    fn default() -> Self {
        Self {
            replacement: SlotReplacement::BlendOut,
            on_owner_exit: PlaybackStop::BlendOut,
        }
    }
}

/// Compiled 2D skeletal montage asset (`acacia.animation2d.montage`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Montage2D {
    pub(crate) version: u16,
    pub(crate) slot: String,
    pub(crate) sections: Vec<MontageSection2D>,
    pub(crate) duration: f32,
    pub(crate) blend_in: BlendParams2D,
    pub(crate) blend_out: BlendParams2D,
    pub(crate) blend_out_trigger: f32,
    pub(crate) interruption: MontageInterruption2D,
}

impl Resource for Montage2D {}

impl Asset for Montage2D {
    const TYPE_NAME: &'static str = "acacia.animation2d.montage";
}

impl Montage2D {
    pub(crate) fn slot_name(&self) -> &str {
        &self.slot
    }

    pub(crate) fn sections(&self) -> &[MontageSection2D] {
        &self.sections
    }

    #[cfg(feature = "render")]
    pub(crate) fn interruption(&self) -> MontageInterruption2D {
        self.interruption
    }

    pub(crate) fn section_index(&self, name: &str) -> Option<u16> {
        self.sections.iter().position(|s| s.name == name).map(|i| i as u16)
    }

    fn default_section_links(&self) -> Vec<Option<u16>> {
        self.sections
            .iter()
            .map(|s| s.next_section.as_ref().and_then(|n| self.section_index(n)))
            .collect()
    }
}

/// Encodes a [`Montage2D`] into typed-payload binary bytes.
pub fn encode_montage_2d(montage: &Montage2D) -> Result<Vec<u8>, acacia_binary::BinaryError> {
    typed_payload::encode(Montage2D::TYPE_NAME, montage)
}

/// Decodes a [`Montage2D`] from typed-payload binary bytes.
pub fn decode_montage_2d(bytes: &[u8]) -> Result<Montage2D, AssetError> {
    let montage: Montage2D =
        typed_payload::decode(Montage2D::TYPE_NAME, bytes).map_err(|err| AssetError::Deserialize(err.to_string()))?;
    validate_decoded_montage(&montage).map_err(|err| AssetError::Deserialize(err.to_string()))?;
    Ok(montage)
}

fn validate_decoded_montage(montage: &Montage2D) -> Result<(), InvalidMontage2D> {
    if montage.version != 0 {
        return Err(InvalidMontage2D(format!(
            "unsupported Montage2D version {}; expected 0",
            montage.version
        )));
    }
    if montage.slot.trim().is_empty() {
        return Err(InvalidMontage2D("the montage names no slot".into()));
    }
    if !montage.duration.is_finite() || montage.duration < 0.0 {
        return Err(InvalidMontage2D(format!(
            "montage duration must be finite and non-negative, got {}",
            montage.duration
        )));
    }
    for (label, blend) in [("blend-in", montage.blend_in), ("blend-out", montage.blend_out)] {
        if !blend.duration.is_finite() || blend.duration < 0.0 {
            return Err(InvalidMontage2D(format!(
                "{label} needs a finite time of 0 or more, not {}",
                blend.duration
            )));
        }
        blend
            .curve
            .validate()
            .map_err(|err| InvalidMontage2D(format!("{label} curve: {err}")))?;
    }
    if !montage.blend_out_trigger.is_finite() || montage.blend_out_trigger < 0.0 {
        return Err(InvalidMontage2D(format!(
            "blend-out trigger needs a finite time of 0 or more, not {}",
            montage.blend_out_trigger
        )));
    }
    if montage.sections.is_empty() {
        return Err(InvalidMontage2D("the montage has no sections".into()));
    }
    if montage.sections.len() > MAX_MONTAGE_SECTIONS_2D {
        return Err(InvalidMontage2D(format!(
            "montage section count {} exceeds maximum {MAX_MONTAGE_SECTIONS_2D}",
            montage.sections.len()
        )));
    }
    let mut names = HashSet::with_capacity(montage.sections.len());
    for section in &montage.sections {
        if section.name.trim().is_empty() {
            return Err(InvalidMontage2D("a section has no name".into()));
        }
        if !names.insert(section.name.as_str()) {
            return Err(InvalidMontage2D(format!("section {:?} is named twice", section.name)));
        }
    }
    for section in &montage.sections {
        let name = &section.name;
        if section.clip == AssetId::NIL {
            return Err(InvalidMontage2D(format!("section {name:?} has a nil clip id")));
        }
        if !(section.clip_start.is_finite() && section.clip_end.is_finite())
            || section.clip_start < 0.0
            || section.clip_start >= section.clip_end
        {
            return Err(InvalidMontage2D(format!(
                "section {name:?} needs 0 <= start < end, not {} to {}",
                section.clip_start, section.clip_end
            )));
        }
        if !section.speed.is_finite() || section.speed == 0.0 {
            return Err(InvalidMontage2D(format!(
                "section {name:?} needs a finite, nonzero rate, not {}",
                section.speed
            )));
        }
        if let Some(next) = &section.next_section
            && !names.contains(next.as_str())
        {
            return Err(InvalidMontage2D(format!(
                "section {name:?} links to {next:?}, which does not exist"
            )));
        }
        if section.tags.len() > MAX_MONTAGE_SECTION_TAGS_2D {
            return Err(InvalidMontage2D(format!(
                "section {name:?} tag count {} exceeds maximum {MAX_MONTAGE_SECTION_TAGS_2D}",
                section.tags.len()
            )));
        }
        let span = section.clip_end - section.clip_start;
        for tag in &section.tags {
            if tag.name.trim().is_empty() {
                return Err(InvalidMontage2D(format!("section {name:?} has an unnamed event")));
            }
            let start = animation_tag_start_time(tag);
            let end = animation_tag_end_time(tag);
            if !(start.is_finite() && end.is_finite()) || start < 0.0 || start > end || end > span + 1e-6 {
                return Err(InvalidMontage2D(format!(
                    "event {:?} needs 0 <= start <= end <= {span} on section {name:?}",
                    tag.name
                )));
            }
        }
    }
    Ok(())
}

/// `.acaciadata` loader for [`Montage2D`], registering clip dependencies.
pub struct Montage2DLoader;

impl AssetLoader for Montage2DLoader {
    type Asset = Montage2D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Montage2D, AssetError> {
        let montage = decode_montage_2d(bytes)?;
        let mut seen = Vec::new();
        for section in &montage.sections {
            if section.clip != AssetId::NIL && !seen.contains(&section.clip) {
                seen.push(section.clip);
                ctx.add_dependency(section.clip);
            }
        }
        Ok(montage)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// Engine-internal options for starting a [`Montage2D`] on an [`crate::Animator2D`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MontagePlayOptions2D {
    pub speed: f32,
    pub owner: PlaybackOwner,
    pub replacement: SlotReplacement,
    pub on_owner_exit: PlaybackStop,
}

impl MontagePlayOptions2D {
    pub fn new(replacement: SlotReplacement) -> Self {
        Self {
            speed: 1.0,
            owner: PlaybackOwner::NONE,
            replacement,
            on_owner_exit: PlaybackStop::BlendOut,
        }
    }

    pub fn authored(montage: &Montage2D) -> Self {
        Self {
            on_owner_exit: montage.interruption.on_owner_exit,
            ..Self::new(montage.interruption.replacement)
        }
    }
}

/// Section a link exited during one tick and the clip range covered before exit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionExit2D {
    pub section: u16,
    pub from: f32,
    pub to: f32,
}

/// Per-entity runtime state of a playing or fading [`Montage2D`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MontageInstance2D {
    pub montage_id: AssetId,
    pub handle: PlaybackHandle,
    pub current_section: u16,
    pub cursor: f32,
    pub blend_weight: f32,
    pub phase: MontagePhase2D,
    pub section_links: Vec<Option<u16>>,
    pub speed: f32,
    pub on_owner_exit: PlaybackStop,
    pub(crate) blend_elapsed: f32,
    pub(crate) blend_out_from: f32,
}

impl MontageInstance2D {
    pub fn new(montage: &Montage2D, handle: PlaybackHandle, montage_id: AssetId, speed: f32) -> Self {
        let section_links = montage.default_section_links();
        let cursor = montage
            .sections
            .first()
            .map(|section| section.entry_cursor(speed))
            .unwrap_or(0.0);
        let phase = if montage.blend_in.duration > 0.0 {
            MontagePhase2D::BlendIn
        } else {
            MontagePhase2D::Playing
        };
        Self {
            montage_id,
            handle,
            current_section: 0,
            cursor,
            blend_weight: if phase == MontagePhase2D::BlendIn { 0.0 } else { 1.0 },
            phase,
            section_links,
            speed,
            on_owner_exit: PlaybackStop::BlendOut,
            blend_elapsed: 0.0,
            blend_out_from: 1.0,
        }
    }

    /// Advances the montage by `dt`, updating blend-in/blend-out weights and
    /// section transitions. Returns the section exited when following a link.
    pub fn tick(&mut self, dt: f32, montage: &Montage2D) -> Option<SectionExit2D> {
        if self.phase == MontagePhase2D::Finished {
            return None;
        }
        let Some(section) = montage.sections.get(usize::from(self.current_section)) else {
            self.phase = MontagePhase2D::Finished;
            return None;
        };

        let rate = self.speed * section.speed;
        let from = self.cursor;
        self.cursor += dt * rate;

        match self.phase {
            MontagePhase2D::BlendIn => {
                let blend_dur = montage.blend_in.duration;
                if blend_dur > 0.0 {
                    self.blend_elapsed += dt;
                    let raw_t = (self.blend_elapsed / blend_dur).min(1.0);
                    self.blend_weight = montage.blend_in.curve.evaluate(raw_t);
                    if raw_t >= 1.0 {
                        self.blend_weight = 1.0;
                        self.phase = MontagePhase2D::Playing;
                        self.blend_elapsed = 0.0;
                    }
                } else {
                    self.blend_weight = 1.0;
                    self.phase = MontagePhase2D::Playing;
                }
                self.follow_sections(montage, section, rate, from)
            }
            MontagePhase2D::Playing => self.follow_sections(montage, section, rate, from),
            MontagePhase2D::BlendOut => {
                self.cursor = self.cursor.clamp(section.clip_start, section.clip_end);
                let blend_dur = montage.blend_out.duration;
                if blend_dur > 0.0 {
                    self.blend_elapsed += dt;
                    let raw_t = (self.blend_elapsed / blend_dur).min(1.0);
                    self.blend_weight = self.blend_out_from * (1.0 - montage.blend_out.curve.evaluate(raw_t));
                    if raw_t >= 1.0 {
                        self.blend_weight = 0.0;
                        self.phase = MontagePhase2D::Finished;
                    }
                } else {
                    self.blend_weight = 0.0;
                    self.phase = MontagePhase2D::Finished;
                }
                None
            }
            MontagePhase2D::Finished => None,
        }
    }

    pub fn jump_to_section(&mut self, montage: &Montage2D, section_name: &str) -> bool {
        let Some(idx) = montage.section_index(section_name) else {
            return false;
        };
        let Some(section) = montage.sections.get(usize::from(idx)) else {
            return false;
        };
        self.current_section = idx;
        self.cursor = section.entry_cursor(self.speed);
        true
    }

    pub fn set_next_section(&mut self, montage: &Montage2D, from: &str, to: &str) -> bool {
        let (Some(from_idx), Some(to_idx)) = (montage.section_index(from), montage.section_index(to)) else {
            return false;
        };
        let Some(link) = self.section_links.get_mut(usize::from(from_idx)) else {
            return false;
        };
        *link = Some(to_idx);
        true
    }

    /// Begins blend-out from the current weight so mid-blend-in stop never pops.
    pub fn stop(&mut self) {
        if self.phase != MontagePhase2D::Finished && self.phase != MontagePhase2D::BlendOut {
            self.phase = MontagePhase2D::BlendOut;
            self.blend_elapsed = 0.0;
            self.blend_out_from = self.blend_weight;
        }
    }

    pub fn is_finished(&self) -> bool {
        self.phase == MontagePhase2D::Finished
    }

    #[cfg(feature = "render")]
    pub(crate) fn has_ended(&self) -> bool {
        matches!(self.phase, MontagePhase2D::BlendOut | MontagePhase2D::Finished)
    }

    fn follow_sections(
        &mut self,
        montage: &Montage2D,
        section: &MontageSection2D,
        rate: f32,
        from: f32,
    ) -> Option<SectionExit2D> {
        let reverse = rate < 0.0;
        let ended = if reverse {
            self.cursor <= section.clip_start
        } else {
            self.cursor >= section.clip_end
        };
        let next = self
            .section_links
            .get(usize::from(self.current_section))
            .copied()
            .flatten();
        match next {
            Some(next_idx) if ended => {
                let Some(next_section) = montage.sections.get(usize::from(next_idx)) else {
                    self.current_section = next_idx;
                    self.blend_weight = 0.0;
                    self.phase = MontagePhase2D::Finished;
                    return None;
                };
                let left = self.current_section;
                self.current_section = next_idx;
                self.cursor = next_section.entry_cursor(self.speed);
                return Some(SectionExit2D {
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

    fn begin_blend_out(&mut self, montage: &Montage2D) {
        if montage.blend_out.duration > 0.0 {
            self.phase = MontagePhase2D::BlendOut;
            self.blend_elapsed = 0.0;
            self.blend_out_from = self.blend_weight;
        } else {
            self.blend_weight = 0.0;
            self.phase = MontagePhase2D::Finished;
        }
    }
}

/// Fading montage that lost its slot or reached its end.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutgoingMontage2D {
    pub slot: String,
    pub instance: MontageInstance2D,
}

/// Availability of a [`Montage2D`] asset during evaluation.
pub enum MontageAssetState2D {
    Ready(Arc<Montage2D>),
    Loading,
    Lost,
}
