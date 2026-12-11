use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_ui_api::UiElementId;
use acacia_ui_api::motion::{
    UiAnimTarget, UiFillMode, UiIterationCount, UiKeyframeTrackInput, UiPlayState, UiPlaybackDirection,
    UiPropertyTrackCurve, UiTransitionCandidate,
};
use acacia_ui_style::{
    ComputedStyle, FillMode, IterationCount, KeyframesRule, MediaEnvironment, PlayState, PlaybackDirection, Stylesheet,
};

use super::{CanvasMotionBatch, ElementMotionUpdate};
use crate::mounted::MountedNode;

pub(super) fn suppressed_targets(node: &MountedNode) -> Vec<UiAnimTarget> {
    let mut suppressed: Vec<UiAnimTarget> = node
        .immediate_styles
        .iter()
        .copied()
        .map(UiAnimTarget::Longhand)
        .collect();
    for entry in &node.immediate_material_properties {
        if entry.active_value.is_some() {
            suppressed.push(UiAnimTarget::MaterialProperty(entry.property.clone()));
        }
    }
    for entry in &node.timeline_overrides {
        if entry.count > 0 && !suppressed.contains(&entry.target) {
            suppressed.push(entry.target.clone());
        }
    }
    suppressed
}

pub(super) fn record_element_motion(
    batch: &mut CanvasMotionBatch,
    element: UiElementId,
    check_transitions: bool,
    suppressed: Vec<UiAnimTarget>,
    transitions: Vec<UiTransitionCandidate>,
    animations: Vec<UiKeyframeTrackInput>,
) {
    if let Some(existing) = batch.elements.iter_mut().find(|entry| entry.element == element) {
        existing.check_transitions |= check_transitions;
        existing.suppressed = suppressed;
        existing.animations = animations;
        for candidate in transitions {
            if let Some(prev) = existing
                .transitions
                .iter_mut()
                .find(|entry| entry.target == candidate.target)
            {
                prev.event_property = candidate.event_property;
                prev.new_value = candidate.new_value;
                prev.duration_secs = candidate.duration_secs;
                prev.delay_secs = candidate.delay_secs;
                prev.timing = candidate.timing;
            } else {
                existing.transitions.push(candidate);
            }
        }
        return;
    }
    batch.elements.push(ElementMotionUpdate {
        element,
        check_transitions,
        suppressed,
        transitions,
        animations,
    });
}

pub(super) fn collect_transition_candidates(
    old_style: &ComputedStyle,
    new_style: &ComputedStyle,
    suppressed: &[UiAnimTarget],
    released_timeline: &[UiAnimTarget],
) -> Vec<UiTransitionCandidate> {
    let mut candidates = Vec::new();
    for row in acacia_ui_style::longhands() {
        let id = row.id();
        let target = UiAnimTarget::Longhand(id);
        if suppressed.contains(&target) {
            continue;
        }
        let Some(declared) = acacia_ui_style::transition_for(new_style, id) else {
            continue;
        };
        // Releasing a timeline override snaps back to the underlying CSS/script
        // layer instead of starting a spurious transition from the timeline value.
        let source_style = if released_timeline.contains(&target) {
            new_style
        } else {
            old_style
        };
        candidates.push(UiTransitionCandidate {
            target,
            event_property: id,
            old_value: row.animatable_value(source_style),
            new_value: row.animatable_value(new_style),
            duration_secs: declared.duration_secs,
            delay_secs: declared.delay_secs,
            timing: declared.timing_function,
        });
    }
    if !old_style.material_properties.is_empty() || !new_style.material_properties.is_empty() {
        let material_event_id = acacia_ui_style::longhand_id("-acacia-material").expect("a canonical longhand");
        let names: BTreeSet<&str> = old_style
            .material_properties
            .keys()
            .chain(new_style.material_properties.keys())
            .map(String::as_str)
            .collect();
        for name in names {
            let target = UiAnimTarget::MaterialProperty(name.to_owned());
            if suppressed.contains(&target) {
                continue;
            }
            let Some(declared) = acacia_ui_style::transition_for_material(new_style, name) else {
                continue;
            };
            let source_style = if released_timeline.contains(&target) {
                new_style
            } else {
                old_style
            };
            candidates.push(UiTransitionCandidate {
                target,
                event_property: material_event_id,
                old_value: source_style.material_properties.get(name).cloned(),
                new_value: new_style.material_properties.get(name).cloned(),
                duration_secs: declared.duration_secs,
                delay_secs: declared.delay_secs,
                timing: declared.timing_function,
            });
        }
    }
    candidates
}

fn rule_named<'a>(stylesheets: &'a [Stylesheet], name: &str) -> Option<&'a KeyframesRule> {
    stylesheets
        .iter()
        .rev()
        .find_map(|sheet| sheet.keyframes.iter().rev().find(|rule| rule.name == name))
}

fn convert_iteration_count(count: IterationCount) -> UiIterationCount {
    match count {
        IterationCount::Finite(n) => UiIterationCount::Finite(n),
        IterationCount::Infinite => UiIterationCount::Infinite,
    }
}

fn convert_direction(direction: PlaybackDirection) -> UiPlaybackDirection {
    match direction {
        PlaybackDirection::Normal => UiPlaybackDirection::Normal,
        PlaybackDirection::Reverse => UiPlaybackDirection::Reverse,
        PlaybackDirection::Alternate => UiPlaybackDirection::Alternate,
        PlaybackDirection::AlternateReverse => UiPlaybackDirection::AlternateReverse,
    }
}

fn convert_fill_mode(fill: FillMode) -> UiFillMode {
    match fill {
        FillMode::None => UiFillMode::None,
        FillMode::Forwards => UiFillMode::Forwards,
        FillMode::Backwards => UiFillMode::Backwards,
        FillMode::Both => UiFillMode::Both,
    }
}

fn convert_play_state(play_state: PlayState) -> UiPlayState {
    match play_state {
        PlayState::Running => UiPlayState::Running,
        PlayState::Paused => UiPlayState::Paused,
    }
}

pub(super) fn compile_animation_inputs(
    stylesheets: &[Stylesheet],
    style: &ComputedStyle,
    media: MediaEnvironment,
) -> Vec<UiKeyframeTrackInput> {
    if style.animation_name.is_empty() {
        return Vec::new();
    }
    let context = acacia_ui_style::units::Context {
        font_size: style.font_size,
        root_font_size: style.root_font_size,
        viewport: media.viewport,
        container: None,
        safe_area: media.safe_area,
        keyboard_inset_bottom: media.keyboard_inset_bottom,
    };
    let mut inputs = Vec::new();
    for declared in acacia_ui_style::keyframes::animations(style) {
        let Some(name) = declared.name else {
            continue;
        };
        let Some(rule) = rule_named(stylesheets, name) else {
            continue;
        };
        let timeline = acacia_ui_style::keyframes::compile(rule, &declared, style, &context);
        let tracks: Vec<UiPropertyTrackCurve> = timeline
            .tracks
            .iter()
            .map(|track| match track.target() {
                acacia_ui_style::AnimationTarget::Longhand(id) => UiPropertyTrackCurve {
                    target: UiAnimTarget::Longhand(*id),
                    curve: track.curve().clone(),
                    baseline: acacia_ui_style::descriptor(*id).and_then(|row| row.animatable_value(style)),
                },
                acacia_ui_style::AnimationTarget::MaterialProperty(name) => UiPropertyTrackCurve {
                    target: UiAnimTarget::MaterialProperty(name.clone()),
                    curve: track.curve().clone(),
                    baseline: style.material_properties.get(name).cloned(),
                },
            })
            .collect();
        inputs.push(UiKeyframeTrackInput {
            name: name.to_owned(),
            tracks: Arc::from(tracks),
            duration_secs: timeline.duration_secs,
            delay_secs: timeline.delay_secs,
            iteration_count: convert_iteration_count(timeline.iteration_count),
            direction: convert_direction(timeline.direction),
            fill: convert_fill_mode(timeline.fill),
            play_state: convert_play_state(declared.play_state),
            timing: timeline.timing,
        });
    }
    inputs
}
