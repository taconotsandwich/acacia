//! The animations a document runs: what an element's declarations mount, and
//! what a frame writes from them.
//!
//! An element's eight `animation-*` lists say which `@keyframes` rules it
//! runs and how; the rules say what those runs move. Putting the two together
//! is [`acacia_ui_style::keyframes::compile`], and it happens where the style
//! is resolved, because a timeline is worth what the element's own style makes
//! of it: the lengths in a keyframe are read against this element's font size
//! and this surface's viewport, and the values it moves from are the ones the
//! cascade just settled.
//!
//! What a frame does with them is written through the one sampler beside the
//! property registry, so an animation costs exactly what the longhands it
//! moves say they cost. It runs before the transition tick, which is the order
//! CSS states: a transition writes over what an animation produced.
//!
//! An animation's start, after its delay, its end, and its being stopped part
//! way are reported as animation events named by the `@keyframes` rule, from
//! the elements something listens to. One whose every property is under an
//! immediate style reports nothing: none of the values it writes are showing.

use acacia_app::Time;
use acacia_ecs::World;
use acacia_ui_api::{UiEventId, UiEventKey, UiEventPhase};
use acacia_ui_core::animation::AnimationState;
use acacia_ui_layout::{DirtyFlags, computed_to_taffy};
use acacia_ui_style::animation::{self, Composited};
use acacia_ui_style::keyframes::{self, KeyframesRule};
use acacia_ui_style::{ComputedStyle, MediaEnvironment, Stylesheet, UiDamage, units};
use acacia_value::Value;

use super::motion_events;
use crate::mounted::{MountedUiInstance, UiDocumentStore};

// ---------------------------------------------------------------------------
// Mounting: what a restyle starts, keeps running, and stops
// ---------------------------------------------------------------------------

/// Bring the animations mounted on one element into line with the style the
/// cascade has just settled for it.
pub fn mount_for_node(
    state: &mut MountedUiInstance,
    node: u32,
    style: &ComputedStyle,
    media: MediaEnvironment,
    time_secs: f64,
) {
    // An element that names no animation and runs none is the common case, and
    // asking the stylesheets about it is work no frame has to do.
    let names_nothing = style.animation_name.iter().all(Option::is_none);
    if names_nothing && !state.animations.contains_key(&node) {
        return;
    }
    let mut mounted = state.animations.remove(&node).unwrap_or_default();
    let stopped = mount(&state.stylesheets, &mut mounted, style, media, time_secs);
    if !mounted.is_empty() {
        state.animations.insert(node, mounted);
    }
    // Stopping an animation that started and has not ended cancels it.
    for animation in stopped {
        if animation.underway()
            && reports(&animation, &state.nodes[node as usize])
            && motion_events::heard(state.dom(), node, UiEventId::Animation)
        {
            let key = UiEventKey::animation(&animation.name, UiEventPhase::Cancel);
            motion_events::owe(state, node, key);
        }
    }
}

/// Whether `animation` has anything to report on a node holding `immediate`
/// under an immediate style: it has, unless every property it moves is held.
fn target_held_in(
    immediate_styles: &[acacia_ui_api::UiPropertyId],
    immediate_material_properties: &[crate::mounted::ImmediateMaterialOverride],
    target: &acacia_ui_style::AnimationTarget,
) -> bool {
    match target {
        acacia_ui_style::AnimationTarget::Longhand(id) => immediate_styles.contains(id),
        acacia_ui_style::AnimationTarget::MaterialProperty(name) => immediate_material_properties
            .iter()
            .any(|held| held.property == *name && held.active_value.is_some()),
    }
}

fn target_held(node: &crate::mounted::MountedNode, target: &acacia_ui_style::AnimationTarget) -> bool {
    target_held_in(&node.immediate_styles, &node.immediate_material_properties, target)
}

fn reports(animation: &AnimationState, node: &crate::mounted::MountedNode) -> bool {
    let tracks = &animation.timeline.tracks;
    tracks.is_empty() || tracks.iter().any(|track| !target_held(node, track.target()))
}

/// The animations `style` declares, mounted over the ones already running.
///
/// The list is rebuilt from the declarations every restyle, which is what
/// stops an animation the element no longer names. An animation it still names
/// keeps the clock it had: a restyle has not restarted anything just by
/// happening. Answers the animations it stopped.
fn mount(
    stylesheets: &[Stylesheet],
    mounted: &mut Vec<AnimationState>,
    style: &ComputedStyle,
    media: MediaEnvironment,
    time_secs: f64,
) -> Vec<AnimationState> {
    if media.reduced_motion {
        // The same answer transitions give a reader who asked for less
        // motion: the values the cascade settled, rather than any movement
        // through them.
        return std::mem::take(mounted);
    }
    let context = units::Context {
        font_size: style.font_size,
        root_font_size: style.root_font_size,
        viewport: media.viewport,
        safe_area: media.safe_area,
    };
    let mut running: Vec<Option<AnimationState>> = std::mem::take(mounted).into_iter().map(Some).collect();
    for declared in keyframes::animations(style) {
        // An entry naming nothing, or naming a rule no sheet declares, holds
        // its place in the eight lists and moves nothing.
        let Some(name) = declared.name else {
            continue;
        };
        let Some(rule) = rule_named(stylesheets, name) else {
            continue;
        };
        let timeline = keyframes::compile(rule, &declared, style, &context);
        let mut animation = match take_named(&mut running, name) {
            Some(mut animation) => {
                animation.timeline = timeline;
                animation
            }
            None => AnimationState::new(name, timeline, time_secs),
        };
        animation.set_play_state(declared.play_state, time_secs);
        mounted.push(animation.against(style));
    }
    running.into_iter().flatten().collect()
}

/// The `@keyframes` rule `name` finds, or `None` when no sheet declares one.
///
/// A name written twice is answered by the last rule to declare it, which is
/// what the cascade does with everything else written twice; the sheets are in
/// cascade order, so the search runs back through them.
fn rule_named<'a>(stylesheets: &'a [Stylesheet], name: &str) -> Option<&'a KeyframesRule> {
    stylesheets
        .iter()
        .rev()
        .find_map(|sheet| sheet.keyframes.iter().rev().find(|rule| rule.name == name))
}

/// The animation of `name` the element was already running, taken out of the
/// list so that a name declared twice keeps two clocks rather than one.
fn take_named(running: &mut [Option<AnimationState>], name: &str) -> Option<AnimationState> {
    running
        .iter_mut()
        .find(|slot| slot.as_ref().is_some_and(|state| state.name == name))
        .and_then(Option::take)
}

// ---------------------------------------------------------------------------
// The tick: what the mounted animations write this frame
// ---------------------------------------------------------------------------

/// Advance every canvas's animations, and publish the movement events the
/// canvas owes, the ones its restyle owed included.
pub fn ui_animation_system(world: &mut World) {
    let resources = world.resources();
    let time = resources.borrow::<Time>();
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UiActionSink::new);
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for (&canvas, state) in store.iter_mut() {
        let time_secs = super::clock_time_secs(time.as_deref(), state.clock);
        tick_animations_for_canvas(state, time_secs);
        motion_events::publish(state, stream.as_mut(), canvas);
    }
}

pub fn tick_animations_for_canvas(state: &mut MountedUiInstance, time_secs: f64) {
    let mut owed = Vec::new();
    let MountedUiInstance {
        dom,
        nodes,
        animations,
        layout_tree,
        compositor_opacity,
        inline_layout,
        ..
    } = state;
    for (&node_idx, mounted) in animations.iter_mut() {
        let Some(node) = nodes.get_mut(node_idx as usize) else {
            continue;
        };

        // Every animation composes with the value the cascade settled rather
        // than with what a frame last wrote, so those values go back first.
        // That is also what leaves them showing under an animation that is
        // still waiting out its delay, or is over and fills nothing.
        for animation in mounted.iter() {
            animation.restore_where(&mut node.computed_style, |target| {
                !target_held_in(&node.immediate_styles, &node.immediate_material_properties, target)
            });
        }

        let mut any_layout = false;
        let mut any_paint = false;
        // What the compositor is asked to carry for this node this frame, and
        // whether an animation stopped on it.
        let mut promoted: Option<f32> = None;
        let mut stopped = false;
        // Whether anything hears this node's animations, asked once one has
        // something to say.
        let mut heard = None;
        for animation in mounted.iter_mut() {
            // A held animation crosses no edge: it starts, and ends, for
            // anyone watching only on frames some value of it shows.
            if reports(animation, node) {
                for phase in animation.crossed(time_secs) {
                    if *heard.get_or_insert_with(|| motion_events::heard(dom, node_idx, UiEventId::Animation)) {
                        owed.push((node_idx, UiEventKey::animation(&animation.name, phase)));
                    }
                }
            }
            let elapsed_secs = animation.elapsed(time_secs);
            let moving = animation.moving(time_secs);
            let costs = animation.costs(time_secs);
            stopped |= costs && !moving;
            for (segment, segment_elapsed_secs) in animation.timeline.segments_at(elapsed_secs) {
                if target_held(node, &segment.target) {
                    continue;
                }
                let sample = animation::sample(&mut node.computed_style, &segment, segment_elapsed_secs);

                // A key inside a run ends a segment, not the animation: a
                // promoted property is carried by the compositor for as long
                // as the animation is still moving it, whatever the sampler
                // makes of the one segment it was asked about.
                let carried = match sample.composited {
                    Composited::No => None,
                    Composited::Multiply(value) => Some(value),
                    Composited::Done => match (moving, &segment.end) {
                        (true, Value::Float(value)) => Some(*value as f32),
                        _ => None,
                    },
                };
                promoted = carried.or(promoted);

                // What the compositor carries is not painted, so it costs the
                // frame nothing until it is handed back.
                if costs && carried.is_none() {
                    any_layout |= sample.damage.contains(UiDamage::LAYOUT);
                    any_paint |= sample.damage.contains(UiDamage::PAINT);
                }
            }
        }

        match promoted {
            Some(value) => {
                compositor_opacity.insert(node_idx, value);
            }
            // An animation that has stopped hands back what it was carrying,
            // which is the one repaint a promotion costs. Until then the value
            // is left alone: a transition may be carrying it instead.
            None if stopped => any_paint |= compositor_opacity.remove(&node_idx).is_some(),
            None => {}
        }

        if any_paint || any_layout {
            node.mark(DirtyFlags::PAINT_DIRTY);
        }
        if any_layout {
            inline_layout.invalidate_inputs(node_idx);
            node.mark(DirtyFlags::LAYOUT_DIRTY);
            // Layout reads the style, so the interpolated value has to reach
            // it the same way a cascaded one does.
            let taffy_style = computed_to_taffy(&node.computed_style);
            if let Some(taffy_id) = node.taffy_node {
                layout_tree.set_style(taffy_id, taffy_style);
            }
        }
    }
    for (node, key) in owed {
        motion_events::owe(state, node, key);
    }
}
