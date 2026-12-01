//! Animations as a mounted document holds them: which timeline a node is
//! running, when it started, and whether its clock is moving.
//!
//! The timeline itself - the keys, the pacing, how many runs there are - is
//! [`acacia_ui_style::animation::timeline`], and the values it produces are
//! written by the one sampler beside it. What belongs here is the part a
//! mounted node owns and a stylesheet cannot state: the clock an animation is
//! read against, and what pausing does to it.

use std::collections::HashMap;

use acacia_ui_api::UiEventPhase;
use acacia_ui_style::ComputedStyle;
use acacia_ui_style::animation::AnimationTarget;
use acacia_ui_style::animation::timeline::Timeline;
use acacia_ui_style::property::PlayState;
use acacia_ui_style::property::registry;
use acacia_value::Value;

/// One animation running on one node.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationState {
    /// The `@keyframes` rule this animation runs, which is what says whether a
    /// restyle left it running or started a different one in its place.
    pub name: String,
    /// What the animation moves, and the timing it moves by.
    pub timeline: Timeline,
    /// The value the cascade gave every longhand the timeline moves, as it
    /// stood when the animation was last mounted.
    underlying: Vec<(AnimationTarget, Option<Value>)>,
    /// When the animation was started, on the clock the animation tick reads.
    start_time_secs: f64,
    /// Where the clock stopped, for as long as the animation is paused.
    paused_elapsed_secs: Option<f32>,
    /// Whether a frame has already been charged for the animation stopping.
    settled: bool,
    /// Whether a frame has seen the animation past its delay.
    begun: bool,
    /// Whether a frame has seen the animation's last run complete.
    ended: bool,
}

impl AnimationState {
    /// An animation of `name`'s `timeline`, started at `start_time_secs` and
    /// running.
    pub fn new(name: &str, timeline: Timeline, start_time_secs: f64) -> Self {
        Self {
            name: name.to_owned(),
            timeline,
            underlying: Vec::new(),
            start_time_secs,
            paused_elapsed_secs: None,
            settled: false,
            begun: false,
            ended: false,
        }
    }

    /// The same animation, holding the values `style` gives the longhands it
    /// moves.
    ///
    /// This is the animation's origin: what shows through wherever the
    /// animation writes nothing, and what an implicit first or last key holds.
    /// It is taken from the cascaded style rather than from the style a frame
    /// last wrote, so an animation composes with the cascade instead of with
    /// its own previous output.
    pub fn against(mut self, style: &ComputedStyle) -> Self {
        self.underlying = self
            .timeline
            .tracks
            .iter()
            .filter_map(|track| {
                let target = track.target().clone();
                match &target {
                    AnimationTarget::Longhand(id) => {
                        let descriptor = registry::descriptor(*id)?;
                        Some((target, Some(descriptor.animatable_value(style)?)))
                    }
                    AnimationTarget::MaterialProperty(name) => {
                        let value = style.material_properties.get(name).cloned();
                        Some((target, value))
                    }
                }
            })
            .collect();
        self
    }

    /// Write the cascaded values back over `style`.
    ///
    /// A frame does this before sampling, so that an animation that has
    /// nothing to write at that moment - one still waiting out its delay, or
    /// one over and filling nothing - leaves the cascaded value showing rather
    /// than whatever it last wrote.
    pub fn restore(&self, style: &mut ComputedStyle) {
        self.restore_where(style, |_| true);
    }

    /// Restore only targets the caller allows this animation to own.
    pub fn restore_where(&self, style: &mut ComputedStyle, accepts: impl Fn(&AnimationTarget) -> bool) {
        for (target, value) in &self.underlying {
            if !accepts(target) {
                continue;
            }
            match (target, value) {
                (AnimationTarget::Longhand(id), Some(value)) => {
                    if let Some(descriptor) = registry::descriptor(*id) {
                        descriptor.set_animatable_value(style, value);
                    }
                }
                (AnimationTarget::Longhand(_), None) => {}
                (AnimationTarget::MaterialProperty(name), Some(value)) => {
                    style.material_properties.insert(name.clone(), value.clone());
                }
                (AnimationTarget::MaterialProperty(name), None) => {
                    style.material_properties.remove(name);
                }
            }
        }
    }

    /// How long this animation has been running at `time_secs`.
    ///
    /// It is negative for as long as the animation is waiting out a delay, and
    /// it stands still while the animation is paused.
    pub fn elapsed(&self, time_secs: f64) -> f32 {
        match self.paused_elapsed_secs {
            Some(elapsed_secs) => elapsed_secs,
            None => (time_secs - self.start_time_secs) as f32,
        }
    }

    /// Whether this animation still has a value to give that is not the one
    /// it already gave.
    ///
    /// An animation that is paused, that is over, or whose runs take no time
    /// stands still: whatever it wrote last is what it writes now.
    pub fn moving(&self, time_secs: f64) -> bool {
        self.play_state() == PlayState::Running && self.timeline.running_at(self.elapsed(time_secs))
    }

    /// Whether writing this animation's values at `time_secs` costs the node
    /// anything, remembering the answer for the next frame to read.
    ///
    /// An animation standing still writes the value it already wrote, which a
    /// node has already paid for. The one frame it stops on still costs what
    /// stopping costs: that is the frame the value it leaves behind has to be
    /// painted on, and the frame a promoted property is handed back.
    pub fn costs(&mut self, time_secs: f64) -> bool {
        let moving = self.moving(time_secs);
        let costs = moving || !self.settled;
        self.settled = !moving;
        costs
    }

    /// The edges of the animation a frame at `time_secs` crosses, remembering
    /// that it has crossed them.
    ///
    /// The animation starts on the first frame that sees it past its delay and
    /// ends on the first that sees its last run complete; each edge is crossed
    /// once, and one frame can cross both. A paused clock crosses nothing, and
    /// an animation that runs forever never ends.
    pub fn crossed(&mut self, time_secs: f64) -> impl Iterator<Item = UiEventPhase> + use<> {
        let elapsed_secs = self.elapsed(time_secs);
        let starts = !self.begun && elapsed_secs >= self.timeline.delay_secs;
        self.begun |= starts;
        let ends = self.begun && !self.ended && !self.timeline.running_at(elapsed_secs);
        self.ended |= ends;
        [(starts, UiEventPhase::Start), (ends, UiEventPhase::End)]
            .into_iter()
            .filter_map(|(crossed, phase)| crossed.then_some(phase))
    }

    /// Whether a frame has seen the animation start and not yet end, which is
    /// what makes stopping it a cancellation.
    pub fn underway(&self) -> bool {
        self.begun && !self.ended
    }

    /// Whether the clock is moving.
    pub fn play_state(&self) -> PlayState {
        match self.paused_elapsed_secs {
            Some(_) => PlayState::Paused,
            None => PlayState::Running,
        }
    }

    /// Stop or restart the clock, keeping the place it had reached.
    ///
    /// A paused animation carries on from where it stopped rather than from
    /// where it would have been had it kept running, which is the whole of
    /// what `animation-play-state` says and the reason the clock is state a
    /// node owns rather than a subtraction anyone can do.
    pub fn set_play_state(&mut self, play_state: PlayState, time_secs: f64) {
        match (play_state, self.paused_elapsed_secs) {
            (PlayState::Paused, None) => {
                self.paused_elapsed_secs = Some(self.elapsed(time_secs));
            }
            (PlayState::Running, Some(elapsed_secs)) => {
                self.start_time_secs = time_secs - elapsed_secs as f64;
                self.paused_elapsed_secs = None;
            }
            _ => {}
        }
    }
}

/// Active animations for a canvas, keyed by DOM node index.
pub type ActiveAnimations = HashMap<u32, Vec<AnimationState>>;

#[cfg(test)]
#[path = "tests/animation/mod.rs"]
mod tests;
