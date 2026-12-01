//! Declarative per-event, per-phase UI audio cues (`audio-cue-*`).

use acacia_core::AssetId;
use acacia_ui_api::{UiEventId, UiEventPhase};
use serde::{Deserialize, Serialize};

/// Audio asset referenced by a declarative UI audio cue
/// (`none | url("...") | asset("<uuid>")`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AudioCueSource {
    /// No audio cue.
    #[default]
    None,
    /// A project/asset key or URL string.
    Url(String),
    /// A resolved asset identifier.
    Asset(AssetId),
}

impl AudioCueSource {
    /// Whether this source names no asset.
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None) || matches!(self, Self::Url(url) if url.is_empty())
    }
}

/// One declarative UI audio cue: the sound asset to play and its per-cue linear gain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioCue {
    pub source: AudioCueSource,
    pub volume: f32,
}

impl Default for AudioCue {
    fn default() -> Self {
        Self::NONE
    }
}

impl AudioCue {
    /// The silent / unset cue (`none`).
    pub const NONE: Self = Self {
        source: AudioCueSource::None,
        volume: 1.0,
    };

    /// A cue referencing an asset key or URL string at unity gain.
    pub fn url(url: impl Into<String>) -> Self {
        let url = url.into();
        if url.is_empty() {
            Self::NONE
        } else {
            Self {
                source: AudioCueSource::Url(url),
                volume: 1.0,
            }
        }
    }

    /// A cue referencing a resolved [`AssetId`] at unity gain.
    pub fn asset(id: AssetId) -> Self {
        if id == AssetId::NIL {
            Self::NONE
        } else {
            Self {
                source: AudioCueSource::Asset(id),
                volume: 1.0,
            }
        }
    }

    /// Returns this cue scaled by `volume` (clamped to finite non-negative gain;
    /// `None` keeps `volume == 1.0` so `none` has one canonical value).
    pub fn with_volume(mut self, volume: f32) -> Self {
        if self.is_none() {
            return Self::NONE;
        }
        self.volume = if volume.is_finite() && volume >= 0.0 {
            volume
        } else {
            1.0
        };
        self
    }

    /// Whether this cue is silent / unset.
    pub fn is_none(&self) -> bool {
        self.source.is_none()
    }

    /// Parses an HTML attribute or runtime cue value:
    /// `none`, CSS syntax (`url(...)`, `asset("<uuid>")`, `"..."`), or a bare
    /// path / UUID, each optionally followed by a finite non-negative gain.
    ///
    /// Returns `None` for empty strings, `$param` placeholders, or malformed values.
    pub fn parse_attribute(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('$') {
            return None;
        }
        if trimmed.eq_ignore_ascii_case("none") {
            return Some(Self::NONE);
        }
        let mut parser = cssparser::Parser::new(trimmed);
        if let Ok(cue) = crate::parser::advanced::parse_audio_cue(&mut parser)
            && parser.expect_exhausted().is_ok()
        {
            return Some(cue);
        }
        if trimmed.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("url("))
            || trimmed.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("asset("))
        {
            return None;
        }
        let (head, volume) = match trimmed.rsplit_once(char::is_whitespace) {
            Some((prefix, tail)) => match tail.trim().parse::<f32>() {
                Ok(vol) if vol.is_finite() && vol >= 0.0 => (prefix.trim_end(), Some(vol)),
                _ => (trimmed, None),
            },
            None => (trimmed, None),
        };
        if head.is_empty() || head.starts_with('$') || head.eq_ignore_ascii_case("none") {
            return None;
        }
        let cue = if let Ok(id) = head.parse::<AssetId>() {
            Self::asset(id)
        } else {
            Self::url(head)
        };
        Some(match volume {
            Some(vol) => cue.with_volume(vol),
            None => cue,
        })
    }
}

/// Every `(UiEventId, UiEventPhase)` slot that supports a declarative audio cue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum AudioCueSlot {
    HoverStart = 0,
    HoverEnd = 1,
    PressStart = 2,
    PressEnd = 3,
    PressCancel = 4,
    Click = 5,
    FocusStart = 6,
    FocusEnd = 7,
    Submit = 8,
    SubmitCancel = 9,
    Change = 10,
    Command = 11,
    PopupStart = 12,
    PopupEnd = 13,
    DragStart = 14,
    DragEnd = 15,
    DragCancel = 16,
    DragOverStart = 17,
    DragOverEnd = 18,
    DragOverCancel = 19,
    ScrollEnd = 20,
    MountStart = 21,
    TransitionStart = 22,
    TransitionEnd = 23,
    TransitionCancel = 24,
    AnimationStart = 25,
    AnimationEnd = 26,
    AnimationCancel = 27,
}

/// Metadata linking an [`AudioCueSlot`] to its CSS property, optional shorthand, and `(UiEventId, UiEventPhase)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioCueSlotMeta {
    pub slot: AudioCueSlot,
    pub property_id: u32,
    pub css_name: &'static str,
    pub event: UiEventId,
    pub phase: UiEventPhase,
    pub shorthand: Option<&'static str>,
}

const fn slot_meta(
    slot: AudioCueSlot,
    property_id: u32,
    css_name: &'static str,
    event: UiEventId,
    phase: UiEventPhase,
    shorthand: Option<&'static str>,
) -> AudioCueSlotMeta {
    AudioCueSlotMeta {
        slot,
        property_id,
        css_name,
        event,
        phase,
        shorthand,
    }
}

/// Canonical table of every UI audio cue longhand slot, ordered by property id.
pub const AUDIO_CUE_SLOTS: &[AudioCueSlotMeta] = &[
    slot_meta(
        AudioCueSlot::HoverStart,
        460,
        "audio-cue-hover-start",
        UiEventId::Hover,
        UiEventPhase::Start,
        Some("audio-cue-hover"),
    ),
    slot_meta(
        AudioCueSlot::HoverEnd,
        461,
        "audio-cue-hover-end",
        UiEventId::Hover,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::PressStart,
        462,
        "audio-cue-press-start",
        UiEventId::Press,
        UiEventPhase::Start,
        Some("audio-cue-press"),
    ),
    slot_meta(
        AudioCueSlot::PressEnd,
        463,
        "audio-cue-press-end",
        UiEventId::Press,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::PressCancel,
        464,
        "audio-cue-press-cancel",
        UiEventId::Press,
        UiEventPhase::Cancel,
        None,
    ),
    slot_meta(
        AudioCueSlot::Click,
        465,
        "audio-cue-click",
        UiEventId::Click,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::FocusStart,
        466,
        "audio-cue-focus-start",
        UiEventId::Focus,
        UiEventPhase::Start,
        Some("audio-cue-focus"),
    ),
    slot_meta(
        AudioCueSlot::FocusEnd,
        467,
        "audio-cue-focus-end",
        UiEventId::Focus,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::Submit,
        468,
        "audio-cue-submit",
        UiEventId::Submit,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::SubmitCancel,
        469,
        "audio-cue-submit-cancel",
        UiEventId::Submit,
        UiEventPhase::Cancel,
        None,
    ),
    slot_meta(
        AudioCueSlot::Change,
        470,
        "audio-cue-change",
        UiEventId::Change,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::Command,
        471,
        "audio-cue-command",
        UiEventId::Command,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::PopupStart,
        472,
        "audio-cue-popup-start",
        UiEventId::Popup,
        UiEventPhase::Start,
        Some("audio-cue-popup"),
    ),
    slot_meta(
        AudioCueSlot::PopupEnd,
        473,
        "audio-cue-popup-end",
        UiEventId::Popup,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::DragStart,
        474,
        "audio-cue-drag-start",
        UiEventId::Drag,
        UiEventPhase::Start,
        Some("audio-cue-drag"),
    ),
    slot_meta(
        AudioCueSlot::DragEnd,
        475,
        "audio-cue-drag-end",
        UiEventId::Drag,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::DragCancel,
        476,
        "audio-cue-drag-cancel",
        UiEventId::Drag,
        UiEventPhase::Cancel,
        None,
    ),
    slot_meta(
        AudioCueSlot::DragOverStart,
        477,
        "audio-cue-drag-over-start",
        UiEventId::DragOver,
        UiEventPhase::Start,
        Some("audio-cue-drag-over"),
    ),
    slot_meta(
        AudioCueSlot::DragOverEnd,
        478,
        "audio-cue-drag-over-end",
        UiEventId::DragOver,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::DragOverCancel,
        479,
        "audio-cue-drag-over-cancel",
        UiEventId::DragOver,
        UiEventPhase::Cancel,
        None,
    ),
    slot_meta(
        AudioCueSlot::ScrollEnd,
        480,
        "audio-cue-scroll-end",
        UiEventId::Scroll,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::MountStart,
        481,
        "audio-cue-mount-start",
        UiEventId::Mount,
        UiEventPhase::Start,
        Some("audio-cue-mount"),
    ),
    slot_meta(
        AudioCueSlot::TransitionStart,
        482,
        "audio-cue-transition-start",
        UiEventId::Transition,
        UiEventPhase::Start,
        None,
    ),
    slot_meta(
        AudioCueSlot::TransitionEnd,
        483,
        "audio-cue-transition-end",
        UiEventId::Transition,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::TransitionCancel,
        484,
        "audio-cue-transition-cancel",
        UiEventId::Transition,
        UiEventPhase::Cancel,
        None,
    ),
    slot_meta(
        AudioCueSlot::AnimationStart,
        485,
        "audio-cue-animation-start",
        UiEventId::Animation,
        UiEventPhase::Start,
        None,
    ),
    slot_meta(
        AudioCueSlot::AnimationEnd,
        486,
        "audio-cue-animation-end",
        UiEventId::Animation,
        UiEventPhase::End,
        None,
    ),
    slot_meta(
        AudioCueSlot::AnimationCancel,
        487,
        "audio-cue-animation-cancel",
        UiEventId::Animation,
        UiEventPhase::Cancel,
        None,
    ),
];

/// CSS property name of the inherited per-element cue gain multiplier.
pub const AUDIO_CUE_VOLUME_PROPERTY: &str = "audio-cue-volume";

impl AudioCueSlot {
    pub const COUNT: usize = 28;

    /// Returns the slot metadata for this variant.
    pub const fn meta(self) -> &'static AudioCueSlotMeta {
        &AUDIO_CUE_SLOTS[self as usize]
    }

    /// Resolves `(event, phase)` to its matching cue slot, if supported.
    pub const fn from_event(event: UiEventId, phase: UiEventPhase) -> Option<Self> {
        let mut i = 0;
        while i < AUDIO_CUE_SLOTS.len() {
            let entry = &AUDIO_CUE_SLOTS[i];
            if entry.event as u8 == event as u8 && entry.phase as u8 == phase as u8 {
                return Some(entry.slot);
            }
            i += 1;
        }
        None
    }

    /// Returns the canonical CSS longhand name for this slot.
    pub const fn css_name(self) -> &'static str {
        self.meta().css_name
    }

    /// Returns the optional CSS shorthand name for this slot (`Start` alias).
    pub const fn shorthand_name(self) -> Option<&'static str> {
        self.meta().shorthand
    }

    /// Returns `(event, phase)` matched by this slot.
    pub const fn event_and_phase(self) -> (UiEventId, UiEventPhase) {
        let meta = self.meta();
        (meta.event, meta.phase)
    }

    /// Whether `name` names any cue source property or shorthand (excluding `audio-cue-volume`).
    pub fn is_cue_source_name(name: &str) -> bool {
        AUDIO_CUE_SLOTS
            .iter()
            .any(|meta| meta.css_name == name || meta.shorthand == Some(name))
    }

    /// Whether `name` names any audio cue property or shorthand (including `audio-cue-volume`).
    pub fn is_audio_cue_name(name: &str) -> bool {
        name == AUDIO_CUE_VOLUME_PROPERTY || Self::is_cue_source_name(name)
    }
}

/// Per-element resolved audio cue table and inherited gain multiplier on [`crate::ComputedStyle`].
#[derive(Debug, Clone, PartialEq)]
pub struct AudioCues {
    /// Inherited gain multiplier applied to all cues on this element (`>= 0.0`, default `1.0`).
    pub volume: f32,
    slots: Option<Box<[AudioCue; AudioCueSlot::COUNT]>>,
}

impl Default for AudioCues {
    fn default() -> Self {
        Self {
            volume: 1.0,
            slots: None,
        }
    }
}

impl AudioCues {
    /// Returns the cue stored in `slot`, or `&AudioCue::NONE` when unset.
    pub fn get_slot(&self, slot: AudioCueSlot) -> &AudioCue {
        self.slots
            .as_ref()
            .map_or(&AudioCue::NONE, |slots| &slots[slot as usize])
    }

    /// Sets `slot` to `cue`, allocating storage only when non-empty and releasing
    /// storage when every slot becomes `none`.
    pub fn set_slot(&mut self, slot: AudioCueSlot, cue: AudioCue) {
        if cue.is_none() {
            if let Some(slots) = self.slots.as_mut() {
                slots[slot as usize] = AudioCue::NONE;
                if slots.iter().all(AudioCue::is_none) {
                    self.slots = None;
                }
            }
            return;
        }
        let slots = self
            .slots
            .get_or_insert_with(|| Box::new(std::array::from_fn(|_| AudioCue::NONE)));
        slots[slot as usize] = cue;
    }

    /// Returns the cue configured for `(event, phase)`, if any and non-empty.
    pub fn get(&self, event: UiEventId, phase: UiEventPhase) -> Option<&AudioCue> {
        let slot = AudioCueSlot::from_event(event, phase)?;
        let cue = self.get_slot(slot);
        (!cue.is_none()).then_some(cue)
    }

    /// Whether any slot for `event` (across any phase) is configured on this style.
    pub fn has_event(&self, event: UiEventId) -> bool {
        let Some(slots) = self.slots.as_ref() else {
            return false;
        };
        AUDIO_CUE_SLOTS
            .iter()
            .any(|meta| meta.event == event && !slots[meta.slot as usize].is_none())
    }

    /// Resolves `(source, effective_volume)` for `(event, phase)` if configured.
    pub fn effective_cue(&self, event: UiEventId, phase: UiEventPhase) -> Option<(&AudioCueSource, f32)> {
        let cue = self.get(event, phase)?;
        let volume = if self.volume.is_finite() && self.volume >= 0.0 {
            cue.volume * self.volume
        } else {
            cue.volume
        };
        Some((&cue.source, volume))
    }
}

const _: () = {
    assert!(AUDIO_CUE_SLOTS.len() == AudioCueSlot::COUNT);
};

#[cfg(test)]
#[path = "../tests/property/audio_cues.rs"]
mod tests;
