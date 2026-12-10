//! Audio cue rows: identifiers 460-499.
//!
//! Declarative per-event, per-phase audio cues and an inherited gain
//! multiplier. None changes box geometry or rendered pixels, so every row
//! carries `damage NONE` and is read live during UI event dispatch.

use super::{ComputedStyle, CssProperty};
use crate::property::{AudioCue, AudioCueSlot};

pub(super) fn cue_changed(old: &ComputedStyle, new: &ComputedStyle, slot: AudioCueSlot) -> bool {
    old.audio_cues.get_slot(slot) != new.audio_cues.get_slot(slot)
}

pub(super) fn read_cue(style: &ComputedStyle, slot: AudioCueSlot, wrap: fn(AudioCue) -> CssProperty) -> CssProperty {
    wrap(style.audio_cues.get_slot(slot).clone())
}

macro_rules! rows_audio_cues {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        460, "-acacia-audio-cue-pointerenter", AudioCueHoverStart -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueHoverStart, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueHoverStart(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::HoverStart, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::HoverStart),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::HoverStart, CssProperty::AudioCueHoverStart),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        461, "-acacia-audio-cue-pointerleave", AudioCueHoverEnd -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueHoverEnd, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueHoverEnd(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::HoverEnd, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::HoverEnd),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::HoverEnd, CssProperty::AudioCueHoverEnd),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        462, "-acacia-audio-cue-pointerdown", AudioCuePressStart -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCuePressStart, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCuePressStart(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::PressStart, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::PressStart),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::PressStart, CssProperty::AudioCuePressStart),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        463, "-acacia-audio-cue-pointerup", AudioCuePressEnd -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCuePressEnd, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCuePressEnd(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::PressEnd, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::PressEnd),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::PressEnd, CssProperty::AudioCuePressEnd),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        464, "-acacia-audio-cue-pointercancel", AudioCuePressCancel -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCuePressCancel, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCuePressCancel(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::PressCancel, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::PressCancel),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::PressCancel, CssProperty::AudioCuePressCancel),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        465, "-acacia-audio-cue-click", AudioCueClick -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueClick, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueClick(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::Click, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::Click),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::Click, CssProperty::AudioCueClick),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        466, "-acacia-audio-cue-focus", AudioCueFocusStart -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueFocusStart, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueFocusStart(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::FocusStart, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::FocusStart),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::FocusStart, CssProperty::AudioCueFocusStart),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        467, "-acacia-audio-cue-blur", AudioCueFocusEnd -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueFocusEnd, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueFocusEnd(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::FocusEnd, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::FocusEnd),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::FocusEnd, CssProperty::AudioCueFocusEnd),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        468, "-acacia-audio-cue-submit", AudioCueSubmit -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueSubmit, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueSubmit(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::Submit, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::Submit),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::Submit, CssProperty::AudioCueSubmit),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        469, "-acacia-audio-cue-cancel", AudioCueSubmitCancel -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueSubmitCancel, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueSubmitCancel(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::SubmitCancel, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::SubmitCancel),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::SubmitCancel, CssProperty::AudioCueSubmitCancel),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        470, "-acacia-audio-cue-change", AudioCueChange -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueChange, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueChange(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::Change, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::Change),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::Change, CssProperty::AudioCueChange),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        471, "-acacia-audio-cue-command", AudioCueCommand -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueCommand, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueCommand(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::Command, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::Command),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::Command, CssProperty::AudioCueCommand),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        472, "-acacia-audio-cue-toggle-open", AudioCuePopupStart -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCuePopupStart, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCuePopupStart(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::PopupStart, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::PopupStart),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::PopupStart, CssProperty::AudioCuePopupStart),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        473, "-acacia-audio-cue-toggle-close", AudioCuePopupEnd -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCuePopupEnd, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCuePopupEnd(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::PopupEnd, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::PopupEnd),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::PopupEnd, CssProperty::AudioCuePopupEnd),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        474, "-acacia-audio-cue-dragstart", AudioCueDragStart -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueDragStart, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueDragStart(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::DragStart, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::DragStart),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::DragStart, CssProperty::AudioCueDragStart),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        475, "-acacia-audio-cue-dragend", AudioCueDragEnd -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueDragEnd, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueDragEnd(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::DragEnd, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::DragEnd),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::DragEnd, CssProperty::AudioCueDragEnd),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        476, "-acacia-audio-cue-dragend-cancel", AudioCueDragCancel -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueDragCancel, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueDragCancel(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::DragCancel, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::DragCancel),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::DragCancel, CssProperty::AudioCueDragCancel),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        477, "-acacia-audio-cue-dragenter", AudioCueDragOverStart -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueDragOverStart, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueDragOverStart(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::DragOverStart, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::DragOverStart),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::DragOverStart, CssProperty::AudioCueDragOverStart),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        478, "-acacia-audio-cue-drop", AudioCueDragOverEnd -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueDragOverEnd, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueDragOverEnd(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::DragOverEnd, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::DragOverEnd),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::DragOverEnd, CssProperty::AudioCueDragOverEnd),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        479, "-acacia-audio-cue-dragleave", AudioCueDragOverCancel -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueDragOverCancel, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueDragOverCancel(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::DragOverCancel, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::DragOverCancel),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::DragOverCancel, CssProperty::AudioCueDragOverCancel),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        480, "-acacia-audio-cue-scrollend", AudioCueScrollEnd -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueScrollEnd, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueScrollEnd(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::ScrollEnd, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::ScrollEnd),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::ScrollEnd, CssProperty::AudioCueScrollEnd),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        481, "-acacia-audio-cue-mount", AudioCueMountStart -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueMountStart, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueMountStart(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::MountStart, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::MountStart),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::MountStart, CssProperty::AudioCueMountStart),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        482, "-acacia-audio-cue-transitionstart", AudioCueTransitionStart -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueTransitionStart, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueTransitionStart(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::TransitionStart, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::TransitionStart),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::TransitionStart, CssProperty::AudioCueTransitionStart),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        483, "-acacia-audio-cue-transitionend", AudioCueTransitionEnd -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueTransitionEnd, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueTransitionEnd(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::TransitionEnd, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::TransitionEnd),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::TransitionEnd, CssProperty::AudioCueTransitionEnd),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        484, "-acacia-audio-cue-transitioncancel", AudioCueTransitionCancel -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueTransitionCancel, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueTransitionCancel(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::TransitionCancel, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::TransitionCancel),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::TransitionCancel, CssProperty::AudioCueTransitionCancel),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        485, "-acacia-audio-cue-animationstart", AudioCueAnimationStart -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueAnimationStart, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueAnimationStart(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::AnimationStart, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::AnimationStart),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::AnimationStart, CssProperty::AudioCueAnimationStart),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        486, "-acacia-audio-cue-animationend", AudioCueAnimationEnd -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueAnimationEnd, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueAnimationEnd(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::AnimationEnd, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::AnimationEnd),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::AnimationEnd, CssProperty::AudioCueAnimationEnd),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        487, "-acacia-audio-cue-animationcancel", AudioCueAnimationCancel -> audio_cues,
            grammar grammar!(parse_audio_cue => CssProperty::AudioCueAnimationCancel, values ["none"]),
            initial "none",
            apply |s: &mut ComputedStyle, d: &CssProperty| {
                if let CssProperty::AudioCueAnimationCancel(c) = d {
                    s.audio_cues.set_slot(AudioCueSlot::AnimationCancel, c.clone());
                }
            },
            changed |o: &ComputedStyle, n: &ComputedStyle| cue_changed(o, n, AudioCueSlot::AnimationCancel),
            read |s: &ComputedStyle| read_cue(s, AudioCueSlot::AnimationCancel, CssProperty::AudioCueAnimationCancel),
            kinds [Keyword, AssetId, String], editor control::TEXT, damage NONE;

        490, "-acacia-audio-cue-volume", AudioCueVolume -> audio_cues.volume,
            grammar non_negative_number!(parse_audio_cue_volume => CssProperty::AudioCueVolume),
            initial "1",
            inherit yes,
            kinds [Number], editor control::FACTOR, damage NONE;

        }
    };
}
