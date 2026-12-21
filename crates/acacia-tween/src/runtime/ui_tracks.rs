mod reconcile;

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{ClockId, Entity};
use acacia_curve::Ease;
use acacia_ecs::World;
use acacia_ui_api::action::{UIEventKey, UIEventPhase};
use acacia_ui_api::motion::{
    UIAnimTarget, UICssPropertyWrite, UIFillMode, UIIterationCount, UIKeyframeTrackInput, UIMotionHost, UIPlayState,
    UIPlaybackDirection, UIPropertyBackend, UIPropertyPort, UIPropertyTrackCurve, UIPropertyWriteLayer, UIScrollMotion,
    UITransitionCandidate,
};
use acacia_ui_api::{UIElementId, UIPropertyId};
use acacia_value::Value;

use crate::{TweenClock, runtime::TweenRuntime};

pub(crate) type ElementKey = (u64, u32);

#[inline]
pub(crate) fn element_key(element: UIElementId) -> ElementKey {
    (element.slot, element.generation)
}

#[inline]
pub(crate) fn element_from_key((slot, generation): ElementKey) -> UIElementId {
    UIElementId::new(slot, generation)
}

pub(crate) static UI_MOTION_HOST: TweenUIMotionHost = TweenUIMotionHost;

pub(crate) struct TweenUIMotionHost;

impl UIMotionHost for TweenUIMotionHost {
    fn collect_canvas_transition_elements(&self, world: &World, canvas: Entity, out: &mut Vec<UIElementId>) {
        out.clear();
        if let Some(runtime) = world.get_resource::<TweenRuntime>()
            && let Some(tracks) = runtime.ui_tracks.canvases.get(&canvas)
        {
            out.extend(tracks.transitions.keys().copied().map(element_from_key));
        }
    }

    fn reconcile_element_transitions(
        &self,
        world: &mut World,
        canvas: Entity,
        clock: ClockId,
        element: UIElementId,
        reduced_motion: bool,
        candidates: &[UITransitionCandidate],
    ) {
        world.resource_scope::<TweenRuntime, _>(|world, runtime| {
            runtime.ui_tracks.reconcile_transitions(
                world,
                canvas,
                TweenClock::Clock(clock),
                element,
                reduced_motion,
                candidates,
            );
        });
    }

    fn reconcile_element_animations(
        &self,
        world: &mut World,
        canvas: Entity,
        clock: ClockId,
        element: UIElementId,
        reduced_motion: bool,
        inputs: &[UIKeyframeTrackInput],
    ) {
        world.resource_scope::<TweenRuntime, _>(|world, runtime| {
            runtime.ui_tracks.reconcile_animations(
                world,
                canvas,
                TweenClock::Clock(clock),
                element,
                reduced_motion,
                inputs,
            );
        });
    }

    fn flush_restyled_elements(&self, world: &mut World, canvas: Entity, clock: ClockId, elements: &[UIElementId]) {
        world.resource_scope::<TweenRuntime, _>(|world, runtime| {
            runtime
                .ui_tracks
                .flush_restyled(world, canvas, TweenClock::Clock(clock), elements);
        });
    }

    fn sync_canvas_clock(&self, world: &mut World, canvas: Entity, clock: ClockId) {
        if let Some(runtime) = world.get_resource_mut::<TweenRuntime>() {
            runtime.ui_tracks.sync_canvas_clock(canvas, TweenClock::Clock(clock));
        }
    }

    fn clear_canvas(&self, world: &mut World, canvas: Entity) {
        if let Some(runtime) = world.get_resource_mut::<TweenRuntime>() {
            runtime.ui_tracks.clear_canvas(canvas);
        }
    }

    fn prune_element(&self, world: &mut World, canvas: Entity, element: UIElementId) {
        if let Some(runtime) = world.get_resource_mut::<TweenRuntime>() {
            runtime.ui_tracks.prune_element(canvas, element);
        }
    }

    fn has_moving_tracks(&self, world: &World, canvas: Entity) -> bool {
        world
            .get_resource::<TweenRuntime>()
            .is_some_and(|runtime| runtime.ui_tracks.has_moving_tracks(canvas))
    }

    fn start_scroll_motion(&self, world: &World, canvas: Entity, clock: ClockId, node: Entity, motion: UIScrollMotion) {
        if let Some(mut runtime) = world.resources().borrow_mut::<TweenRuntime>() {
            runtime
                .ui_tracks
                .start_scroll_motion(canvas, TweenClock::Clock(clock), node, motion);
        }
    }

    fn stop_scroll_motion(&self, world: &World, canvas: Entity, node: Entity) {
        if let Some(mut runtime) = world.resources().borrow_mut::<TweenRuntime>() {
            runtime.ui_tracks.stop_scroll_motion(canvas, node);
        }
    }

    fn scroll_motion(&self, world: &World, canvas: Entity, node: Entity) -> Option<UIScrollMotion> {
        world
            .resources()
            .borrow::<TweenRuntime>()?
            .ui_tracks
            .scroll_motion(canvas, node)
    }

    fn set_scroll_motion_wrote(&self, world: &World, canvas: Entity, node: Entity, wrote: [f32; 2]) {
        if let Some(mut runtime) = world.resources().borrow_mut::<TweenRuntime>() {
            runtime.ui_tracks.set_scroll_motion_wrote(canvas, node, wrote);
        }
    }

    fn disable_scroll_motion_merge(&self, world: &World, canvas: Entity, node: Entity) {
        if let Some(mut runtime) = world.resources().borrow_mut::<TweenRuntime>() {
            runtime.ui_tracks.disable_scroll_motion_merge(canvas, node);
        }
    }

    fn collect_scroll_motions(
        &self,
        world: &World,
        canvas: Entity,
        only_smooth: bool,
        out: &mut Vec<(Entity, UIScrollMotion)>,
    ) {
        out.clear();
        if let Some(runtime) = world.resources().borrow::<TweenRuntime>() {
            runtime.ui_tracks.collect_scroll_motions(canvas, only_smooth, out);
        }
    }

    fn has_moving_scroll_tracks(&self, world: &World, canvas: Entity, now: f64) -> bool {
        world
            .resources()
            .borrow::<TweenRuntime>()
            .is_some_and(|runtime| runtime.ui_tracks.has_moving_scroll_tracks(canvas, now))
    }
}

#[derive(Debug, Clone)]
pub(crate) struct UIAnimationTrack {
    pub(crate) name: String,
    pub(crate) tracks: Arc<[UIPropertyTrackCurve]>,
    pub(crate) duration_secs: f32,
    pub(crate) delay_secs: f32,
    pub(crate) iteration_count: UIIterationCount,
    pub(crate) direction: UIPlaybackDirection,
    pub(crate) fill: UIFillMode,
    pub(crate) play_state: UIPlayState,
    pub(crate) timing: Ease,
    pub(crate) elapsed_secs: f32,
    pub(crate) settled: bool,
    pub(crate) begun: bool,
    pub(crate) ended: bool,
    pub(crate) last_iteration: u64,
    pub(crate) needs_flush: bool,
    pub(crate) wrote_last_frame: bool,
    pub(crate) costs_this_tick: bool,
}

impl UIAnimationTrack {
    pub(crate) fn progress_at(&self, elapsed_secs: f32) -> Option<f32> {
        let local_secs = elapsed_secs - self.delay_secs;
        if local_secs < 0.0 {
            return self.fill.fills_before().then(|| self.directed(0.0, 0.0));
        }
        let runs = self.iteration_count.count();
        let elapsed_runs = if self.duration_secs > 0.0 {
            local_secs / self.duration_secs
        } else {
            f32::INFINITY
        };
        if elapsed_runs >= runs {
            let (iteration, progress) = self.last_run();
            return self.fill.fills_after().then(|| self.directed(iteration, progress));
        }
        let iteration = elapsed_runs.floor();
        Some(self.directed(iteration, elapsed_runs - iteration))
    }

    pub(crate) fn running_at(&self, elapsed_secs: f32) -> bool {
        let local_secs = elapsed_secs - self.delay_secs;
        if local_secs < 0.0 {
            return true;
        }
        if self.duration_secs > 0.0 {
            local_secs / self.duration_secs < self.iteration_count.count()
        } else {
            false
        }
    }

    pub(crate) fn moving(&self) -> bool {
        self.play_state == UIPlayState::Running && self.running_at(self.elapsed_secs)
    }

    pub(crate) fn underway(&self) -> bool {
        self.begun && !self.ended
    }

    pub(crate) fn completed_iteration(&self) -> u64 {
        if self.duration_secs <= 0.0 {
            return 0;
        }
        let local = (self.elapsed_secs - self.delay_secs).max(0.0);
        if self.running_at(self.elapsed_secs) {
            (local / self.duration_secs).floor().max(0.0) as u64
        } else {
            self.last_run().0.max(0.0) as u64
        }
    }

    fn sample_track(&self, track: &UIPropertyTrackCurve, progress: f32, backend: &dyn UIPropertyBackend) -> Value {
        let keys = track.curve.as_keys().unwrap_or(&[]);
        if keys.is_empty() {
            return Value::from_f32(0.0);
        }
        let index = track.curve.step_index(progress);
        let start = &keys[index];
        let end = keys.get(index + 1).unwrap_or(start);
        let span = (end.time - start.time).max(0.0);
        let t = if span > 0.0 {
            ((progress - start.time) / span).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let eased = start.ease.unwrap_or(self.timing).evaluate(t);
        backend.interpolate_target(&track.target, &start.value, &end.value, eased)
    }

    fn last_run(&self) -> (f32, f32) {
        let runs = self.iteration_count.count();
        if runs <= 0.0 || runs.is_nan() {
            return (0.0, 0.0);
        }
        if !runs.is_finite() {
            return (0.0, 1.0);
        }
        let whole = runs.floor();
        if runs > whole {
            (whole, runs - whole)
        } else {
            (whole - 1.0, 1.0)
        }
    }

    fn directed(&self, iteration: f32, progress: f32) -> f32 {
        if self.direction.reverses(iteration) {
            1.0 - progress
        } else {
            progress
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct UITransitionTrack {
    pub(crate) target: UIAnimTarget,
    pub(crate) event_property: UIPropertyId,
    pub(crate) start: Value,
    pub(crate) end: Value,
    pub(crate) duration_secs: f32,
    pub(crate) delay_secs: f32,
    pub(crate) timing: Ease,
    pub(crate) reversing_adjusted_start: Value,
    pub(crate) reversing_shortening_factor: f32,
    pub(crate) elapsed_since_mount: f32,
    pub(crate) begun: bool,
}

impl UITransitionTrack {
    pub(crate) fn local_elapsed(&self) -> f32 {
        self.elapsed_since_mount - self.delay_secs
    }

    pub(crate) fn progress(&self, local_elapsed: f32) -> f32 {
        if self.duration_secs > 0.0 {
            (local_elapsed / self.duration_secs).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    pub(crate) fn finished(&self) -> bool {
        let local = self.local_elapsed();
        local >= 0.0 && self.progress(local) >= 1.0
    }

    pub(crate) fn eased_progress(&self) -> f32 {
        let local = self.local_elapsed();
        if local < 0.0 {
            0.0
        } else {
            self.timing.evaluate(self.progress(local))
        }
    }

    pub(crate) fn value_at(&self, local_elapsed: f32, backend: &dyn UIPropertyBackend) -> Value {
        if local_elapsed < 0.0 {
            return self.start.clone();
        }
        let eased = self.timing.evaluate(self.progress(local_elapsed));
        backend.interpolate_target(&self.target, &self.start, &self.end, eased)
    }

    pub(crate) fn reversing_shortening_factor_now(&self) -> f32 {
        let progress = self.eased_progress();
        let factor = self.reversing_shortening_factor;
        (progress * factor + (1.0 - factor)).abs().clamp(0.0, 1.0)
    }
}

#[derive(Default)]
pub(crate) struct CanvasTracks {
    pub(crate) clock: TweenClock,
    pub(crate) animations: HashMap<ElementKey, Vec<UIAnimationTrack>>,
    pub(crate) transitions: HashMap<ElementKey, Vec<UITransitionTrack>>,
    pub(crate) scrolls: HashMap<Entity, UIScrollMotion>,
    pub(crate) pending_finalize: Vec<UIElementId>,
    pub(crate) needs_flush_elements: Vec<UIElementId>,
}

struct ElementPropState {
    target: UIAnimTarget,
    layer: UIPropertyWriteLayer,
    value: Option<Value>,
    baseline: Option<Value>,
    moving: bool,
    damage: bool,
    restoring_after_write: bool,
}

#[derive(Default)]
pub(crate) struct UITrackBank {
    pub(crate) canvases: HashMap<Entity, CanvasTracks>,
    canvases_scratch: Vec<Entity>,
    elements_scratch: Vec<UIElementId>,
    dead_scratch: Vec<UIElementId>,
    prop_scratch: Vec<ElementPropState>,
    write_scratch: Vec<UICssPropertyWrite>,
    finalize_scratch: Vec<UIElementId>,
    event_scratch: Vec<(UIElementId, UIEventKey)>,
}

impl UITrackBank {
    pub(crate) fn is_empty(&self) -> bool {
        self.canvases.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.canvases.clear();
    }

    pub(crate) fn clear_canvas(&mut self, canvas: Entity) {
        self.canvases.remove(&canvas);
    }

    pub(crate) fn prune_element(&mut self, canvas: Entity, element: UIElementId) {
        let Some(tracks) = self.canvases.get_mut(&canvas) else {
            return;
        };
        let key = element_key(element);
        tracks.animations.remove(&key);
        tracks.transitions.remove(&key);
        tracks.pending_finalize.retain(|el| *el != element);
        tracks.needs_flush_elements.retain(|el| *el != element);
        if tracks.animations.is_empty() && tracks.transitions.is_empty() && tracks.scrolls.is_empty() {
            self.canvases.remove(&canvas);
        }
    }

    pub(crate) fn sync_canvas_clock(&mut self, canvas: Entity, clock: TweenClock) {
        if let Some(tracks) = self.canvases.get_mut(&canvas) {
            tracks.clock = clock;
        }
    }

    pub(crate) fn has_moving_tracks(&self, canvas: Entity) -> bool {
        let Some(tracks) = self.canvases.get(&canvas) else {
            return false;
        };
        !tracks.transitions.is_empty()
            || tracks.animations.values().flatten().any(UIAnimationTrack::moving)
            || !tracks.scrolls.is_empty()
    }

    pub(crate) fn start_scroll_motion(
        &mut self,
        canvas: Entity,
        clock: TweenClock,
        node: Entity,
        motion: UIScrollMotion,
    ) {
        let tracks = self.canvases.entry(canvas).or_default();
        tracks.clock = clock;
        tracks.scrolls.insert(node, motion);
    }

    pub(crate) fn stop_scroll_motion(&mut self, canvas: Entity, node: Entity) {
        let Some(tracks) = self.canvases.get_mut(&canvas) else {
            return;
        };
        tracks.scrolls.remove(&node);
        if tracks.animations.is_empty() && tracks.transitions.is_empty() && tracks.scrolls.is_empty() {
            self.canvases.remove(&canvas);
        }
    }

    pub(crate) fn scroll_motion(&self, canvas: Entity, node: Entity) -> Option<UIScrollMotion> {
        self.canvases.get(&canvas)?.scrolls.get(&node).copied()
    }

    pub(crate) fn set_scroll_motion_wrote(&mut self, canvas: Entity, node: Entity, wrote: [f32; 2]) {
        if let Some(motion) = self
            .canvases
            .get_mut(&canvas)
            .and_then(|tracks| tracks.scrolls.get_mut(&node))
        {
            motion.wrote = wrote;
        }
    }

    pub(crate) fn disable_scroll_motion_merge(&mut self, canvas: Entity, node: Entity) {
        if let Some(motion) = self
            .canvases
            .get_mut(&canvas)
            .and_then(|tracks| tracks.scrolls.get_mut(&node))
        {
            motion.merges = false;
        }
    }

    pub(crate) fn collect_scroll_motions(
        &self,
        canvas: Entity,
        only_smooth: bool,
        out: &mut Vec<(Entity, UIScrollMotion)>,
    ) {
        if let Some(tracks) = self.canvases.get(&canvas) {
            for (&node, &motion) in &tracks.scrolls {
                if !only_smooth || motion.smooth {
                    out.push((node, motion));
                }
            }
            out.sort_unstable_by_key(|&(node, _)| node);
        }
    }

    pub(crate) fn has_moving_scroll_tracks(&self, canvas: Entity, now: f64) -> bool {
        self.canvases
            .get(&canvas)
            .is_some_and(|tracks| tracks.scrolls.values().any(|motion| now < motion.end()))
    }

    pub(crate) fn append_custom_clocks(&self, out: &mut smallvec::SmallVec<[ClockId; 4]>) {
        for tracks in self.canvases.values() {
            if let TweenClock::Clock(id) = tracks.clock
                && !id.is_game()
                && !id.is_real()
                && !out.contains(&id)
            {
                out.push(id);
            }
        }
    }

    pub(crate) fn advance_clock(&mut self, world: &mut World, clock: TweenClock, delta: f64) {
        if self.canvases.is_empty() {
            return;
        }
        let Some(backend) = world.get_resource::<UIPropertyPort>().map(|port| port.backend()) else {
            return;
        };
        self.canvases_scratch.clear();
        for (&canvas, tracks) in &mut self.canvases {
            if let Some(live_clock) = backend.canvas_effective_clock(world, canvas) {
                tracks.clock = TweenClock::Clock(live_clock);
            }
            if tracks.clock == clock {
                self.canvases_scratch.push(canvas);
            }
        }
        for i in 0..self.canvases_scratch.len() {
            let canvas = self.canvases_scratch[i];
            self.step_canvas(world, backend, canvas, delta, None);
        }
    }

    pub(crate) fn flush_restyled(
        &mut self,
        world: &mut World,
        canvas: Entity,
        clock: TweenClock,
        elements: &[UIElementId],
    ) {
        let Some(backend) = world.get_resource::<UIPropertyPort>().map(|port| port.backend()) else {
            return;
        };
        let Some(tracks) = self.canvases.get_mut(&canvas) else {
            return;
        };
        tracks.clock = clock;
        self.step_canvas(world, backend, canvas, 0.0, Some(elements));
    }

    fn step_canvas(
        &mut self,
        world: &mut World,
        backend: &'static dyn UIPropertyBackend,
        canvas: Entity,
        delta: f64,
        only_elements: Option<&[UIElementId]>,
    ) {
        let delta_f32 = delta as f32;
        self.write_scratch.clear();
        self.finalize_scratch.clear();
        self.event_scratch.clear();
        self.elements_scratch.clear();
        self.dead_scratch.clear();

        {
            let Some(tracks) = self.canvases.get(&canvas) else {
                return;
            };
            if let Some(subset) = only_elements {
                for &el in subset {
                    let k = element_key(el);
                    if !self.elements_scratch.contains(&el)
                        && (tracks.animations.contains_key(&k)
                            || tracks.transitions.contains_key(&k)
                            || tracks.pending_finalize.contains(&el))
                    {
                        self.elements_scratch.push(el);
                    }
                }
                for &el in &tracks.needs_flush_elements {
                    if !self.elements_scratch.contains(&el) {
                        self.elements_scratch.push(el);
                    }
                }
            } else {
                for &k in tracks.animations.keys() {
                    self.elements_scratch.push(element_from_key(k));
                }
                for &k in tracks.transitions.keys() {
                    let el = element_from_key(k);
                    if !self.elements_scratch.contains(&el) {
                        self.elements_scratch.push(el);
                    }
                }
                for &el in &tracks.pending_finalize {
                    if !self.elements_scratch.contains(&el) {
                        self.elements_scratch.push(el);
                    }
                }
            }
        }

        for i in 0..self.elements_scratch.len() {
            let element = self.elements_scratch[i];
            if !backend.is_element_alive(world, canvas, element) {
                self.dead_scratch.push(element);
                continue;
            }
            self.evaluate_element(world, backend, canvas, element, delta_f32, only_elements.is_some());
        }

        if let Some(tracks) = self.canvases.get_mut(&canvas) {
            if only_elements.is_some() {
                tracks.needs_flush_elements.clear();
            }
            for &el in &tracks.pending_finalize {
                if !self.finalize_scratch.contains(&el) && !self.dead_scratch.contains(&el) {
                    self.finalize_scratch.push(el);
                }
            }
            tracks.pending_finalize.clear();
            for &dead in &self.dead_scratch {
                let k = element_key(dead);
                tracks.animations.remove(&k);
                tracks.transitions.remove(&k);
            }
            if tracks.animations.is_empty() && tracks.transitions.is_empty() && tracks.scrolls.is_empty() {
                self.canvases.remove(&canvas);
            }
        }

        if !self.write_scratch.is_empty() || !self.finalize_scratch.is_empty() {
            backend.apply_track_writes(world, canvas, &self.write_scratch, &self.finalize_scratch);
        }
        if !self.event_scratch.is_empty() {
            backend.publish_motion_events(world, canvas, &self.event_scratch);
        }
    }

    fn evaluate_element(
        &mut self,
        _world: &World,
        backend: &dyn UIPropertyBackend,
        canvas: Entity,
        element: UIElementId,
        delta: f32,
        restyled: bool,
    ) {
        self.prop_scratch.clear();
        let el_key = element_key(element);
        let Some(canvas_tracks) = self.canvases.get_mut(&canvas) else {
            return;
        };

        let mut any_anim_active = false;
        let mut any_anim_stopped = false;
        if let Some(anims) = canvas_tracks.animations.get_mut(&el_key) {
            for anim in anims.iter_mut() {
                if delta > 0.0 && anim.play_state == UIPlayState::Running {
                    anim.elapsed_secs += delta;
                }
                let iter_now = anim.completed_iteration();
                let starts = !anim.begun && anim.elapsed_secs >= anim.delay_secs;
                if starts {
                    anim.begun = true;
                    anim.last_iteration = iter_now;
                    self.event_scratch
                        .push((element, UIEventKey::animation(&anim.name, UIEventPhase::Start)));
                }
                if anim.begun && !anim.ended && iter_now > anim.last_iteration {
                    for _ in anim.last_iteration..iter_now {
                        self.event_scratch
                            .push((element, UIEventKey::animation(&anim.name, UIEventPhase::Update)));
                    }
                    anim.last_iteration = iter_now;
                }
                let ends = anim.begun && !anim.ended && !anim.running_at(anim.elapsed_secs);
                anim.ended |= ends;
                if ends {
                    self.event_scratch
                        .push((element, UIEventKey::animation(&anim.name, UIEventPhase::End)));
                }
                let moving = anim.moving();
                let flush = restyled || anim.needs_flush;
                anim.needs_flush = false;
                let costs = moving || !anim.settled;
                anim.settled = !moving;
                anim.costs_this_tick = costs;
                if costs || flush {
                    any_anim_active = true;
                }
                if costs && !moving {
                    any_anim_stopped = true;
                }
            }

            if any_anim_active {
                for anim in anims.iter_mut() {
                    let moving = anim.moving();
                    let progress = anim.progress_at(anim.elapsed_secs);
                    let stopping_from_written = anim.wrote_last_frame && progress.is_none();
                    for track in anim.tracks.iter() {
                        let slot = match self.prop_scratch.iter().position(|p| p.target == track.target) {
                            Some(pos) => &mut self.prop_scratch[pos],
                            None => {
                                self.prop_scratch.push(ElementPropState {
                                    target: track.target.clone(),
                                    layer: UIPropertyWriteLayer::CssAnimation,
                                    value: None,
                                    baseline: None,
                                    moving: false,
                                    damage: false,
                                    restoring_after_write: false,
                                });
                                self.prop_scratch.last_mut().expect("pushed")
                            }
                        };
                        if track.baseline.is_some() {
                            slot.baseline = track.baseline.clone();
                        }
                        if let Some(p) = progress {
                            slot.value = Some(anim.sample_track(track, p, backend));
                            slot.layer = UIPropertyWriteLayer::CssAnimation;
                            slot.moving |= moving;
                            slot.damage |= anim.costs_this_tick || restyled;
                            slot.restoring_after_write = false;
                        } else if stopping_from_written {
                            slot.restoring_after_write = true;
                            slot.damage |= true;
                        }
                    }
                    anim.wrote_last_frame = progress.is_some();
                }
            }
        }
        if any_anim_stopped {
            self.finalize_scratch.push(element);
        }

        let mut transition_stopped = false;
        if let Some(transitions) = canvas_tracks.transitions.get_mut(&el_key) {
            transitions.retain_mut(|tr| {
                if delta > 0.0 {
                    tr.elapsed_since_mount += delta;
                }
                let local = tr.local_elapsed();
                let begins = !tr.begun;
                tr.begun |= begins;
                let still_running = local < 0.0 || tr.progress(local) < 1.0;
                let value = tr.value_at(local, backend);

                let slot = match self.prop_scratch.iter().position(|p| p.target == tr.target) {
                    Some(pos) => &mut self.prop_scratch[pos],
                    None => {
                        self.prop_scratch.push(ElementPropState {
                            target: tr.target.clone(),
                            layer: UIPropertyWriteLayer::CssTransition,
                            value: None,
                            baseline: None,
                            moving: false,
                            damage: false,
                            restoring_after_write: false,
                        });
                        self.prop_scratch.last_mut().expect("pushed")
                    }
                };
                slot.layer = UIPropertyWriteLayer::CssTransition;
                slot.value = Some(value);
                slot.moving = still_running;
                slot.damage = true;

                if begins {
                    self.event_scratch
                        .push((element, UIEventKey::transition(tr.event_property, UIEventPhase::Start)));
                }
                if !still_running {
                    transition_stopped = true;
                    self.event_scratch
                        .push((element, UIEventKey::transition(tr.event_property, UIEventPhase::End)));
                }
                still_running
            });
            if transitions.is_empty() {
                canvas_tracks.transitions.remove(&el_key);
            }
        }
        if transition_stopped {
            self.finalize_scratch.push(element);
        }

        for state in &self.prop_scratch {
            if let Some(value) = &state.value {
                self.write_scratch.push(UICssPropertyWrite {
                    element,
                    target: state.target.clone(),
                    layer: state.layer,
                    value: Some(value.clone()),
                    moving: state.moving,
                    damage: state.damage,
                });
            } else if state.baseline.is_some() || state.restoring_after_write {
                self.write_scratch.push(UICssPropertyWrite {
                    element,
                    target: state.target.clone(),
                    layer: state.layer,
                    value: state.baseline.clone(),
                    moving: false,
                    damage: state.restoring_after_write,
                });
            }
        }
    }
}
