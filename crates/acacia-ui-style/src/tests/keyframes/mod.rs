use acacia_core::Vector4;
use acacia_curve::{Ease, StepPosition};

use crate::animation::sample;
use crate::parse_stylesheet;
use crate::property::LengthPercentageAuto;

use super::*;

/// The first `@keyframes` rule `css` declares.
///
/// The rules are read by the same parser an authored sheet goes through, so
/// what these tests compile is what an author would have written.
fn rule(css: &str) -> KeyframesRule {
    let sheet = parse_stylesheet(css).expect("the sheet parses");
    sheet
        .keyframes
        .into_iter()
        .next()
        .expect("the sheet declares a keyframes rule")
}

/// A one-second linear run of `name`, which is the timing every test that is
/// not about timing uses.
fn once(name: &str) -> Animation<'_> {
    Animation {
        name: Some(name),
        duration_secs: 1.0,
        delay_secs: 0.0,
        iteration_count: IterationCount::Finite(1.0),
        direction: PlaybackDirection::Normal,
        fill: FillMode::None,
        play_state: PlayState::Running,
        timing_function: Ease::Linear,
    }
}

/// The identifier of one canonical longhand, by CSS name.
fn animated(css_name: &str) -> UIPropertyId {
    registry::longhand_id(css_name).expect("test names a canonical longhand")
}

/// The track `timeline` moves `css_name` through.
fn track<'a>(timeline: &'a Timeline, css_name: &str) -> &'a Track {
    let property = animated(css_name);
    timeline
        .tracks
        .iter()
        .find(|track| track.target().longhand() == Some(property))
        .unwrap_or_else(|| panic!("nothing moves {css_name}"))
}

/// The keys of `css_name`'s track, as the offsets and numbers they hold.
fn floats(timeline: &Timeline, css_name: &str) -> Vec<(f32, f32)> {
    track(timeline, css_name)
        .keys()
        .iter()
        .map(|key| match &key.value {
            acacia_value::Value::Float(value) => (key.time, *value as f32),
            other => panic!("{css_name} moves through {other:?}"),
        })
        .collect()
}

/// The longhands `timeline` moves, by CSS name and in registry order.
fn moved(timeline: &Timeline) -> Vec<&'static str> {
    timeline
        .tracks
        .iter()
        .filter_map(|track| track.target().longhand().and_then(registry::longhand_css_name))
        .collect()
}

/// `rule` compiled for an element whose style is `base`, run once and linearly.
fn compiled(css: &str, base: &ComputedStyle) -> Timeline {
    let rule = rule(css);
    compile(&rule, &once(&rule.name), base, &units::Context::default())
}

#[test]
fn a_rule_moves_one_track_per_longhand_its_blocks_declare() {
    let timeline = compiled(
        "@keyframes fade { from { opacity: 0; } to { opacity: 1; } }",
        &ComputedStyle::default(),
    );
    assert_eq!(moved(&timeline), ["opacity"]);
    assert_eq!(floats(&timeline, "opacity"), [(0.0, 0.0), (1.0, 1.0)]);
}

#[test]
fn a_block_written_at_several_offsets_says_the_same_thing_at_each() {
    let timeline = compiled(
        "@keyframes pulse { 0%, 100% { opacity: 0.25; } 50% { opacity: 1; } }",
        &ComputedStyle::default(),
    );
    assert_eq!(floats(&timeline, "opacity"), [(0.0, 0.25), (0.5, 1.0), (1.0, 0.25)]);
}

#[test]
fn a_property_first_written_part_way_through_starts_from_the_underlying_value() {
    let base = ComputedStyle {
        opacity: 0.2,
        ..ComputedStyle::default()
    };
    let timeline = compiled("@keyframes half { 50% { opacity: 0.5; } }", &base);
    assert_eq!(
        floats(&timeline, "opacity"),
        [(0.0, 0.2), (0.5, 0.5), (1.0, 0.2)],
        "both ends CSS supplies hold the value the cascade already gave"
    );
}

#[test]
fn a_property_the_cascade_cannot_hand_over_gets_no_ends_supplied() {
    let base = ComputedStyle::default();
    assert_eq!(
        base.width,
        LengthPercentageAuto::Auto,
        "the underlying width is one no animation can move"
    );
    let timeline = compiled("@keyframes wide { 50% { width: 40px; } }", &base);
    assert_eq!(
        floats(&timeline, "width"),
        [(0.5, 40.0)],
        "a track whose ends have nothing to hold holds its one key throughout"
    );
}

#[test]
fn a_keyframe_value_is_worth_what_it_would_have_been_on_the_element() {
    let base = ComputedStyle {
        width: LengthPercentageAuto::Px(10.0),
        ..ComputedStyle::default()
    };
    let rule = rule("@keyframes grow { to { width: 10em; } }");
    let context = units::Context {
        font_size: 20.0,
        ..units::Context::default()
    };
    let timeline = compile(&rule, &once(&rule.name), &base, &context);
    assert_eq!(
        floats(&timeline, "width"),
        [(0.0, 10.0), (1.0, 200.0)],
        "`em` in a keyframe is the element's own font size"
    );
}

#[test]
fn a_key_may_pace_the_movement_that_leaves_it() {
    let timeline = compiled(
        "@keyframes fade {
            from { opacity: 0; animation-timing-function: steps(2); }
            to { opacity: 1; }
        }",
        &ComputedStyle::default(),
    );
    let keys = track(&timeline, "opacity").keys();
    assert_eq!(
        keys[0].ease,
        Some(Ease::Steps {
            count: 2,
            position: StepPosition::JumpEnd,
        })
    );
    assert_eq!(keys[1].ease, None, "a key that states no pacing takes the animation's");
    assert_eq!(
        moved(&timeline),
        ["opacity"],
        "the pacing is not itself something the animation moves"
    );
}

#[test]
fn discrete_longhand_in_keyframes_flips_at_fifty_percent_while_animation_timing_stays_excluded() {
    let base = ComputedStyle {
        display: crate::property::Display::Block,
        ..ComputedStyle::default()
    };
    let timeline = compiled(
        "@keyframes shifty {
            from { display: block; opacity: 0; transition-duration: 2s; }
            to { display: flex; opacity: 1; }
        }",
        &base,
    );
    assert_eq!(moved(&timeline), ["display", "opacity"]);
    let sample_display = |t: f32| {
        let mut s = base.clone();
        for (seg, elapsed) in timeline.segments_at(t) {
            sample(&mut s, &seg, elapsed);
        }
        s.display
    };
    assert_eq!(sample_display(0.49), crate::property::Display::Block);
    assert_eq!(sample_display(0.50), crate::property::Display::Flex);
}

#[test]
fn a_block_that_writes_one_longhand_twice_has_one_key_for_it() {
    let timeline = compiled(
        "@keyframes fade { from { opacity: 0; opacity: 0.25; } to { opacity: 1; } }",
        &ComputedStyle::default(),
    );
    assert_eq!(
        floats(&timeline, "opacity"),
        [(0.0, 0.25), (1.0, 1.0)],
        "one key, holding what the block last said"
    );
}

#[test]
fn a_block_may_move_several_longhands_at_once() {
    let timeline = compiled(
        "@keyframes flash {
            from { opacity: 0; background-color: rgb(0, 0, 0); }
            to { opacity: 1; background-color: rgb(255, 255, 255); }
        }",
        &ComputedStyle::default(),
    );
    assert_eq!(moved(&timeline), ["background-color", "opacity"]);
    assert_eq!(
        track(&timeline, "background-color").keys()[1].value,
        acacia_value::Value::Vec4(Vector4::new(1.0, 1.0, 1.0, 1.0))
    );
}

#[test]
fn the_timing_the_element_declares_is_the_timeline_it_gets() {
    let rule = rule("@keyframes fade { from { opacity: 0; } to { opacity: 1; } }");
    let animation = Animation {
        name: Some("fade"),
        duration_secs: 2.0,
        delay_secs: 0.5,
        iteration_count: IterationCount::Infinite,
        direction: PlaybackDirection::AlternateReverse,
        fill: FillMode::Both,
        play_state: PlayState::Paused,
        timing_function: Ease::Linear,
    };
    let timeline = compile(&rule, &animation, &ComputedStyle::default(), &units::Context::default());
    assert_eq!(timeline.duration_secs, 2.0);
    assert_eq!(timeline.delay_secs, 0.5);
    assert_eq!(timeline.iteration_count, IterationCount::Infinite);
    assert_eq!(timeline.direction, PlaybackDirection::AlternateReverse);
    assert_eq!(timeline.fill, FillMode::Both);
    assert_eq!(timeline.timing, Ease::Linear);
}

#[test]
fn what_a_compiled_rule_writes_is_read_by_the_one_sampler() {
    let base = ComputedStyle {
        opacity: 0.25,
        ..ComputedStyle::default()
    };
    let timeline = compiled("@keyframes half { 50% { opacity: 0.75; } }", &base);
    let mut style = base.clone();
    for (segment, elapsed_secs) in timeline.segments_at(0.25) {
        sample(&mut style, &segment, elapsed_secs);
    }
    assert_eq!(style.opacity, 0.5, "half way to the only key the rule was written at");
}

// -----------------------------------------------------------------------
// The eight lists an element declares
// -----------------------------------------------------------------------

#[test]
fn an_element_that_names_nothing_runs_nothing() {
    let style = ComputedStyle {
        animation_duration: vec![2.0],
        ..ComputedStyle::default()
    };
    assert!(
        animations(&style).all(|declared| declared.name.is_none()),
        "a duration is not an animation"
    );
}

#[test]
fn the_lists_pair_up_by_index_and_the_short_ones_cycle() {
    let style = ComputedStyle {
        animation_name: vec![Some("a".to_owned()), Some("b".to_owned()), None],
        animation_duration: vec![1.0, 2.0],
        animation_delay: vec![0.5],
        animation_direction: vec![PlaybackDirection::Reverse],
        ..ComputedStyle::default()
    };
    let declared: Vec<Animation<'_>> = animations(&style).collect();
    assert_eq!(declared.len(), 3, "`animation-name` says how many there are");
    assert_eq!(
        declared.iter().map(|a| a.name).collect::<Vec<_>>(),
        [Some("a"), Some("b"), None],
        "`none` is an entry, so what follows it keeps its place"
    );
    assert_eq!(
        declared
            .iter()
            .map(|a| (a.duration_secs, a.delay_secs))
            .collect::<Vec<_>>(),
        [(1.0, 0.5), (2.0, 0.5), (1.0, 0.5)],
        "a list runs out and starts again"
    );
    assert!(declared.iter().all(|a| a.direction == PlaybackDirection::Reverse));
    assert!(
        declared.iter().all(|a| a.fill == FillMode::None
            && a.play_state == PlayState::Running
            && a.iteration_count == IterationCount::Finite(1.0)),
        "a list nothing was written to is the one CSS starts it at"
    );
}

#[test]
fn an_empty_list_is_worth_the_value_css_starts_it_at() {
    let style = ComputedStyle {
        animation_name: vec![Some("a".to_owned())],
        animation_duration: Vec::new(),
        animation_timing_function: Vec::new(),
        ..ComputedStyle::default()
    };
    let declared: Vec<Animation<'_>> = animations(&style).collect();
    assert_eq!(declared[0].duration_secs, 0.0);
    assert_eq!(declared[0].timing_function, Ease::CSS_EASE);
}

#[test]
fn keyframes_animate_material_properties_through_canonical_tracks() {
    let timeline = compiled(
        "@keyframes glow { from { -acacia-material-mix: 0; } to { -acacia-material-mix: 1; } }",
        &ComputedStyle::default(),
    );
    assert_eq!(timeline.tracks.len(), 1);
    assert_eq!(timeline.tracks[0].target().material_property(), Some("mix"));

    let mut style = ComputedStyle::default();
    let (segment, elapsed) = timeline
        .segments_at(0.5)
        .next()
        .expect("segment exists halfway through");
    let sample = crate::animation::sample(&mut style, &segment, elapsed);
    assert_eq!(sample.damage, crate::property::registry::UIDamage::PAINT);
    assert!(sample.running);
    assert_eq!(
        style.material_properties.get("mix"),
        Some(&acacia_value::Value::Float(0.5))
    );
}

#[test]
fn duplicate_keyframe_offsets_cascade_and_merge_declarations() {
    let timeline = compiled(
        "@keyframes cascade {
            from { opacity: 0.1; transform: translate(0px, 0px); animation-timing-function: linear; }
            0% { opacity: 0.2; }
            to { opacity: 0.4; }
            100% { opacity: 0.8; }
        }",
        &ComputedStyle::default(),
    );
    assert_eq!(floats(&timeline, "opacity"), [(0.0, 0.2), (1.0, 0.8)]);
    assert_eq!(track(&timeline, "opacity").keys()[0].ease, Some(Ease::Linear));
    let transform_keys = track(&timeline, "transform").keys();
    assert_eq!(transform_keys.len(), 2);
    assert_eq!(transform_keys[0].time, 0.0);
    assert_eq!(transform_keys[1].time, 1.0);
}

#[test]
fn important_declarations_are_ignored_and_transforms_filters_and_percentages_compile() {
    let timeline = compiled(
        "@keyframes reveal {
            from {
                opacity: 0;
                opacity: 1 !important;
                margin-left: 0%;
                transform: translate(0px, 0px) scale(1);
                filter: blur(0px);
            }
            to {
                opacity: 1;
                margin-left: 50%;
                transform: translate(100px, 0px) scale(2);
                filter: blur(8px);
            }
        }",
        &ComputedStyle::default(),
    );
    assert_eq!(moved(&timeline), ["margin-left", "opacity", "transform", "filter"]);
    assert_eq!(floats(&timeline, "opacity"), [(0.0, 0.0), (1.0, 1.0)]);

    let mut style = ComputedStyle::default();
    for (segment, elapsed) in timeline.segments_at(0.5) {
        sample(&mut style, &segment, elapsed);
    }
    assert_eq!(style.opacity, 0.5);
    assert_eq!(style.margin.left, crate::property::LengthPercentageAuto::Percent(25.0));
    assert_eq!(
        style.transform.ops(),
        &[
            crate::transform::TransformOp::Translate(
                crate::property::LengthPercentage::Px(50.0),
                crate::property::LengthPercentage::Px(0.0),
            ),
            crate::transform::TransformOp::Scale(1.5, 1.5),
        ]
    );
    assert_eq!(style.filter.ops(), &[crate::property::FilterOp::Blur(4.0)]);
}

#[test]
fn discrete_longhands_compile_flip_at_fifty_percent_and_preserve_underlying_ends() {
    let base = ComputedStyle {
        display: crate::property::Display::Block,
        visibility: crate::property::Visibility::Visible,
        text_align: acacia_text::TextAlign::Left,
        ..ComputedStyle::default()
    };
    let timeline = compiled(
        "@keyframes flip { 50% { visibility: hidden; display: flex; text-align: center; } }",
        &base,
    );
    assert_eq!(moved(&timeline), ["display", "visibility", "text-align"]);

    let sample_at = |t: f32| {
        let mut s = base.clone();
        for (seg, elapsed) in timeline.segments_at(t) {
            sample(&mut s, &seg, elapsed);
        }
        s
    };

    let early = sample_at(0.24);
    assert_eq!(early.visibility, crate::property::Visibility::Visible);
    assert_eq!(early.display, crate::property::Display::Block);
    assert_eq!(early.text_align, acacia_text::TextAlign::Left);

    let mid_before = sample_at(0.25);
    assert_eq!(mid_before.visibility, crate::property::Visibility::Hidden);
    assert_eq!(mid_before.display, crate::property::Display::Flex);
    assert_eq!(mid_before.text_align, acacia_text::TextAlign::Center);

    let mid_after = sample_at(0.74);
    assert_eq!(mid_after.visibility, crate::property::Visibility::Hidden);
    assert_eq!(mid_after.display, crate::property::Display::Flex);
    assert_eq!(mid_after.text_align, acacia_text::TextAlign::Center);

    let late = sample_at(0.75);
    assert_eq!(late.visibility, crate::property::Visibility::Visible);
    assert_eq!(late.display, crate::property::Display::Block);
    assert_eq!(late.text_align, acacia_text::TextAlign::Left);

    let border_tl = compiled(
        "@keyframes bstyle { from { border-top-style: solid; } to { border-top-style: dashed; } }",
        &base,
    );
    let mut before_half = base.clone();
    for (seg, elapsed) in border_tl.segments_at(0.49) {
        sample(&mut before_half, &seg, elapsed);
    }
    assert_eq!(before_half.border_style.top, crate::property::BorderStyle::Solid);
    let mut at_half = base.clone();
    for (seg, elapsed) in border_tl.segments_at(0.50) {
        sample(&mut at_half, &seg, elapsed);
    }
    assert_eq!(at_half.border_style.top, crate::property::BorderStyle::Dashed);
}

#[test]
fn discrete_grid_line_keyframes_round_trip_signed_line_numbers() {
    let base = ComputedStyle {
        grid_row_placement: crate::property::GridPlacementSpec {
            start: crate::property::GridEdge::Line(-2),
            end: crate::property::GridEdge::Auto,
        },
        ..ComputedStyle::default()
    };
    let timeline = compiled(
        "@keyframes grid_line { from { grid-row-start: -2; } to { grid-row-start: 3; } }",
        &base,
    );
    assert_eq!(moved(&timeline), ["grid-row-start"]);

    let sample_at = |t: f32| {
        let mut s = base.clone();
        for (seg, elapsed) in timeline.segments_at(t) {
            sample(&mut s, &seg, elapsed);
        }
        s.grid_row_placement.start
    };
    assert_eq!(sample_at(0.49), crate::property::GridEdge::Line(-2));
    assert_eq!(sample_at(0.50), crate::property::GridEdge::Line(3));
}
