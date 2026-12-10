//! Declarative per-event, per-phase UI audio cues (`-acacia-audio-cue-*`).

use acacia_core::AssetId;
use acacia_ui_api::audio_cue::AudioCueSource;
use acacia_ui_api::{UiEventId, UiEventPhase};
use serde::{Deserialize, Serialize};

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

    /// Parses a CSS audio cue value: `none` or a URL/string source optionally
    /// followed by a finite non-negative gain.
    ///
    /// Returns `None` for empty strings or malformed values.
    pub fn parse_css(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let mut parser = cssparser::Parser::new(trimmed);
        let cue = crate::parser::advanced::parse_audio_cue(&mut parser).ok()?;
        parser.expect_exhausted().ok()?;
        Some(cue)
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

/// Metadata linking an [`AudioCueSlot`] to its CSS property and `(UiEventId, UiEventPhase)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioCueSlotMeta {
    pub slot: AudioCueSlot,
    pub property_id: u32,
    pub css_name: &'static str,
    pub event: UiEventId,
    pub phase: UiEventPhase,
}

const fn slot_meta(
    slot: AudioCueSlot,
    property_id: u32,
    css_name: &'static str,
    event: UiEventId,
    phase: UiEventPhase,
) -> AudioCueSlotMeta {
    AudioCueSlotMeta {
        slot,
        property_id,
        css_name,
        event,
        phase,
    }
}

/// Canonical table of every UI audio cue longhand slot, ordered by property id.
pub const AUDIO_CUE_SLOTS: &[AudioCueSlotMeta] = &[
    slot_meta(
        AudioCueSlot::HoverStart,
        460,
        "-acacia-audio-cue-pointerenter",
        UiEventId::Hover,
        UiEventPhase::Start,
    ),
    slot_meta(
        AudioCueSlot::HoverEnd,
        461,
        "-acacia-audio-cue-pointerleave",
        UiEventId::Hover,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::PressStart,
        462,
        "-acacia-audio-cue-pointerdown",
        UiEventId::Press,
        UiEventPhase::Start,
    ),
    slot_meta(
        AudioCueSlot::PressEnd,
        463,
        "-acacia-audio-cue-pointerup",
        UiEventId::Press,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::PressCancel,
        464,
        "-acacia-audio-cue-pointercancel",
        UiEventId::Press,
        UiEventPhase::Cancel,
    ),
    slot_meta(
        AudioCueSlot::Click,
        465,
        "-acacia-audio-cue-click",
        UiEventId::Click,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::FocusStart,
        466,
        "-acacia-audio-cue-focus",
        UiEventId::Focus,
        UiEventPhase::Start,
    ),
    slot_meta(
        AudioCueSlot::FocusEnd,
        467,
        "-acacia-audio-cue-blur",
        UiEventId::Focus,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::Submit,
        468,
        "-acacia-audio-cue-submit",
        UiEventId::Submit,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::SubmitCancel,
        469,
        "-acacia-audio-cue-cancel",
        UiEventId::Submit,
        UiEventPhase::Cancel,
    ),
    slot_meta(
        AudioCueSlot::Change,
        470,
        "-acacia-audio-cue-change",
        UiEventId::Change,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::Command,
        471,
        "-acacia-audio-cue-command",
        UiEventId::Command,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::PopupStart,
        472,
        "-acacia-audio-cue-toggle-open",
        UiEventId::Popup,
        UiEventPhase::Start,
    ),
    slot_meta(
        AudioCueSlot::PopupEnd,
        473,
        "-acacia-audio-cue-toggle-close",
        UiEventId::Popup,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::DragStart,
        474,
        "-acacia-audio-cue-dragstart",
        UiEventId::Drag,
        UiEventPhase::Start,
    ),
    slot_meta(
        AudioCueSlot::DragEnd,
        475,
        "-acacia-audio-cue-dragend",
        UiEventId::Drag,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::DragCancel,
        476,
        "-acacia-audio-cue-dragend-cancel",
        UiEventId::Drag,
        UiEventPhase::Cancel,
    ),
    slot_meta(
        AudioCueSlot::DragOverStart,
        477,
        "-acacia-audio-cue-dragenter",
        UiEventId::DragOver,
        UiEventPhase::Start,
    ),
    slot_meta(
        AudioCueSlot::DragOverEnd,
        478,
        "-acacia-audio-cue-drop",
        UiEventId::DragOver,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::DragOverCancel,
        479,
        "-acacia-audio-cue-dragleave",
        UiEventId::DragOver,
        UiEventPhase::Cancel,
    ),
    slot_meta(
        AudioCueSlot::ScrollEnd,
        480,
        "-acacia-audio-cue-scrollend",
        UiEventId::Scroll,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::MountStart,
        481,
        "-acacia-audio-cue-mount",
        UiEventId::Mount,
        UiEventPhase::Start,
    ),
    slot_meta(
        AudioCueSlot::TransitionStart,
        482,
        "-acacia-audio-cue-transitionstart",
        UiEventId::Transition,
        UiEventPhase::Start,
    ),
    slot_meta(
        AudioCueSlot::TransitionEnd,
        483,
        "-acacia-audio-cue-transitionend",
        UiEventId::Transition,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::TransitionCancel,
        484,
        "-acacia-audio-cue-transitioncancel",
        UiEventId::Transition,
        UiEventPhase::Cancel,
    ),
    slot_meta(
        AudioCueSlot::AnimationStart,
        485,
        "-acacia-audio-cue-animationstart",
        UiEventId::Animation,
        UiEventPhase::Start,
    ),
    slot_meta(
        AudioCueSlot::AnimationEnd,
        486,
        "-acacia-audio-cue-animationend",
        UiEventId::Animation,
        UiEventPhase::End,
    ),
    slot_meta(
        AudioCueSlot::AnimationCancel,
        487,
        "-acacia-audio-cue-animationcancel",
        UiEventId::Animation,
        UiEventPhase::Cancel,
    ),
];

/// CSS property name of the inherited per-element cue gain multiplier.
pub const AUDIO_CUE_VOLUME_PROPERTY: &str = "-acacia-audio-cue-volume";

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

    /// Returns `(event, phase)` matched by this slot.
    pub const fn event_and_phase(self) -> (UiEventId, UiEventPhase) {
        let meta = self.meta();
        (meta.event, meta.phase)
    }

    /// Whether `name` names any cue source property (excluding `-acacia-audio-cue-volume`).
    pub fn is_cue_source_name(name: &str) -> bool {
        AUDIO_CUE_SLOTS.iter().any(|meta| meta.css_name == name)
    }

    /// Whether `name` names any audio cue property (including `-acacia-audio-cue-volume`).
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
