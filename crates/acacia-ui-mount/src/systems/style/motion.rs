use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_ui_api::UIElementId;
use acacia_ui_api::motion::{
    UIAnimTarget, UIFillMode, UIIterationCount, UIKeyframeTrackInput, UIPlayState, UIPlaybackDirection,
    UIPropertyTrackCurve, UITransitionCandidate,
};
use acacia_ui_style::units::FontMetrics;
use acacia_ui_style::{
    ComputedStyle, FillMode, IterationCount, KeyframesRule, MediaEnvironment, PlayState, PlaybackDirection, Stylesheet,
};

use super::{CanvasMotionBatch, ElementMotionUpdate};

pub(super) fn record_element_motion(
    batch: &mut CanvasMotionBatch,
    element: UIElementId,
    check_transitions: bool,
    transitions: Vec<UITransitionCandidate>,
    animations: Vec<UIKeyframeTrackInput>,
) {
    if let Some(existing) = batch.elements.iter_mut().find(|entry| entry.element == element) {
        existing.check_transitions |= check_transitions;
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
        transitions,
        animations,
    });
}

pub(super) fn collect_transition_candidates(
    old_style: &ComputedStyle,
    new_style: &ComputedStyle,
) -> Vec<UITransitionCandidate> {
    let mut candidates = Vec::new();
    for row in acacia_ui_style::longhands() {
        let id = row.id();
        let target = UIAnimTarget::Longhand(id);
        let Some(declared) = acacia_ui_style::transition_for(new_style, id) else {
            continue;
        };
        candidates.push(UITransitionCandidate {
            target,
            event_property: id,
            old_value: row.animatable_value(old_style),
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
            let target = UIAnimTarget::MaterialProperty(name.to_owned());
            let Some(declared) = acacia_ui_style::transition_for_material(new_style, name) else {
                continue;
            };
            candidates.push(UITransitionCandidate {
                target,
                event_property: material_event_id,
                old_value: old_style.material_properties.get(name).cloned(),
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

fn convert_iteration_count(count: IterationCount) -> UIIterationCount {
    match count {
        IterationCount::Finite(n) => UIIterationCount::Finite(n),
        IterationCount::Infinite => UIIterationCount::Infinite,
    }
}

fn convert_direction(direction: PlaybackDirection) -> UIPlaybackDirection {
    match direction {
        PlaybackDirection::Normal => UIPlaybackDirection::Normal,
        PlaybackDirection::Reverse => UIPlaybackDirection::Reverse,
        PlaybackDirection::Alternate => UIPlaybackDirection::Alternate,
        PlaybackDirection::AlternateReverse => UIPlaybackDirection::AlternateReverse,
    }
}

fn convert_fill_mode(fill: FillMode) -> UIFillMode {
    match fill {
        FillMode::None => UIFillMode::None,
        FillMode::Forwards => UIFillMode::Forwards,
        FillMode::Backwards => UIFillMode::Backwards,
        FillMode::Both => UIFillMode::Both,
    }
}

fn convert_play_state(play_state: PlayState) -> UIPlayState {
    match play_state {
        PlayState::Running => UIPlayState::Running,
        PlayState::Paused => UIPlayState::Paused,
    }
}

pub(super) fn compile_animation_inputs(
    stylesheets: &[Stylesheet],
    style: &ComputedStyle,
    media: MediaEnvironment,
    fonts: &dyn FontMetrics,
) -> Vec<UIKeyframeTrackInput> {
    if style.animation_name.is_empty() {
        return Vec::new();
    }
    let context = acacia_ui_style::units::Context {
        font_size: style.font_size,
        root_font_size: style.root_font_size,
        line_height: style.line_height.resolve(
            style.font_size,
            fonts.unit_metrics(&style.font_family, style.font_weight, style.font_style),
        ),
        root_line_height: style.root_line_height,
        font_metrics: fonts.unit_metrics(&style.font_family, style.font_weight, style.font_style),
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
        let tracks: Vec<UIPropertyTrackCurve> = timeline
            .tracks
            .iter()
            .map(|track| match track.target() {
                acacia_ui_style::AnimationTarget::Longhand(id) => UIPropertyTrackCurve {
                    target: UIAnimTarget::Longhand(*id),
                    curve: track.curve().clone(),
                    baseline: acacia_ui_style::descriptor(*id).and_then(|row| row.animatable_value(style)),
                },
                acacia_ui_style::AnimationTarget::MaterialProperty(name) => UIPropertyTrackCurve {
                    target: UIAnimTarget::MaterialProperty(name.clone()),
                    curve: track.curve().clone(),
                    baseline: style.material_properties.get(name).cloned(),
                },
            })
            .collect();
        inputs.push(UIKeyframeTrackInput {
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
