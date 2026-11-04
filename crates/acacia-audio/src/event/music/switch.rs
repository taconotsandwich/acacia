//! A switch over music segments. Its labeled parameter selects a case, and its
//! rules say how the music moves there: on which sync point of the segment that
//! plays, through which fades and over which bridge. What comes next starts ahead
//! of that sample and waits for it, so the two meet on a sample whatever blocks
//! render them.

use std::sync::Arc;

use acacia_loader::{Handle, HandleState};

use self::handover::Handover;
use super::boundary::music_boundary;
use super::jump::{MusicEntry, entry_seconds};
use crate::event::concurrency::ConcurrencyPlayback;
use crate::event::nested::ChildRequest;
use crate::event::reference::refuse_cycle;
use crate::event::tick::EventTick;
use crate::event::{
    AudioEventDefinition, AudioEventId, AudioEvents, EventInstance, EventState, Instrument,
    MusicRuleMatch, MusicSwitchContainer, MusicSync, ParameterKind,
};
use crate::{AudioError, Fade, Quantization};

mod handover;

/// How far ahead of its sync point a move starts. Until then a new selection or
/// a pause changes nothing that has been sent.
const LOOKAHEAD_SECONDS: u64 = 1;

/// What a music switch keeps while it plays.
#[derive(Default)]
pub(in crate::event) struct SwitchRun {
    /// The case the current child plays. None is the default event.
    case: Option<usize>,
    /// The case the label selects, whose slot is in `nested.selection`.
    wanted: Option<usize>,
    /// A move this selection started could not go through, and starting it again
    /// would only fail again. A new selection clears it.
    refused: bool,
    bridge_pending: Option<Handle<AudioEventDefinition>>,
    handover: Option<Handover>,
}

/// One tick's inputs that stay the same for all of it.
struct SwitchTick<'a> {
    id: AudioEventId,
    switch: &'a MusicSwitchContainer,
    controls: (f32, f32),
}

impl MusicSwitchContainer {
    /// The position in `rules` of the rule for a move between two labels. None
    /// stands for content no case names, the default event, which only `Any`
    /// matches.
    ///
    /// A rule applies when each of its sides is `Any` or names the label on that
    /// side. Of those, a rule naming both labels goes first, then a rule naming
    /// one of them, then `Any` to `Any`. `Case` to `Any` and `Any` to `Case` rank
    /// the same, so among rules of one rank the first in `rules` wins. With no
    /// rule the music moves at once, without fades.
    pub(in crate::event) fn rule_for(&self, from: Option<&str>, to: Option<&str>) -> Option<usize> {
        let mut best: Option<(u32, usize)> = None;
        for (index, rule) in self.rules.iter().enumerate() {
            let (Some(from), Some(to)) = (named(&rule.from, from), named(&rule.to, to)) else {
                continue;
            };
            if best.is_none_or(|(rank, _)| from + to > rank) {
                best = Some((from + to, index));
            }
        }
        best.map(|(_, index)| index)
    }

    /// What `case` plays, as a position for `event_at`. Cases sharing an event
    /// share it, so moving between them changes nothing that sounds.
    fn slot(&self, case: Option<usize>) -> Option<usize> {
        let event = match case {
            Some(case) => self.cases[case].event.as_str(),
            None => self.default_event.as_deref()?,
        };
        Some(
            self.cases
                .iter()
                .position(|case| case.event == event)
                .unwrap_or(self.cases.len()),
        )
    }

    fn event_at(&self, slot: usize) -> Option<&str> {
        match self.cases.get(slot) {
            Some(case) => Some(&case.event),
            None => self.default_event.as_deref(),
        }
    }

    fn label_of(&self, case: Option<usize>) -> Option<&str> {
        case.map(|case| self.cases[case].label.as_str())
    }

    fn sync_of(&self, rule: Option<usize>) -> &MusicSync {
        match rule {
            Some(rule) => &self.rules[rule].sync,
            None => &MusicSync::Immediate,
        }
    }

    /// The fades of a move, out and in. The same pair crosses the playing segment
    /// into the bridge and the bridge into the destination.
    fn fades_of(&self, rule: Option<usize>) -> (Fade, Fade) {
        rule.map_or((Fade::NONE, Fade::NONE), |rule| {
            (self.rules[rule].fade_out, self.rules[rule].fade_in)
        })
    }
}

/// How specifically one side of a rule matches `label`. None when it does not.
fn named(side: &MusicRuleMatch, label: Option<&str>) -> Option<u32> {
    match side {
        MusicRuleMatch::Any => Some(0),
        MusicRuleMatch::Case { label: case } => (label == Some(case.as_str())).then_some(1),
    }
}

/// Whether a music switch whose segment just ended goes on: a move is under way
/// or wanted. A stop or an error ends it with what is sounding.
pub(super) fn moves_on(instance: &EventInstance) -> bool {
    matches!(instance.definition.instrument, Instrument::MusicSwitch(_))
        && (instance.music.switch.handover.is_some()
            || (instance.state != EventState::Stopping
                && instance.error.is_none()
                && instance.nested.selection.wanted != instance.nested.selection.applied))
}

/// A failure with a segment playing leaves it playing and goes on the event. One
/// that a later tick can get past, or with nothing playing, is for the update.
fn keep_playing(instance: &mut EventInstance, error: AudioError) -> Result<(), AudioError> {
    if instance.nested.children.current.is_none() || retryable(&error) {
        return Err(error);
    }
    instance.error = Some(error.to_string());
    Ok(())
}

fn retryable(error: &AudioError) -> bool {
    matches!(
        error,
        AudioError::CommandQueueFull | AudioError::NoVoiceSlot
    )
}

/// An event's definition, once it has loaded. The handle waits in `pending` until
/// the event starts.
fn resolved(
    pending: &mut Option<Handle<AudioEventDefinition>>,
    tick: &mut EventTick<'_>,
    event: &str,
    what: &str,
) -> Result<Option<Arc<AudioEventDefinition>>, AudioError> {
    let unavailable =
        |reason: String| AudioError::InvalidEvent(format!("{what} '{event}': {reason}"));
    if pending.is_none() {
        *pending =
            Some((tick.resolve_event)(event).map_err(|error| unavailable(error.to_string()))?);
    }
    let handle = pending.as_ref().expect("resolved event");
    if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
        return Err(unavailable(handle.error().map_or_else(
            || "the event asset is missing".into(),
            |error| error.to_string(),
        )));
    }
    Ok(handle.get())
}

impl AudioEvents {
    pub(in crate::event) fn tick_music_switch(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        switch: &MusicSwitchContainer,
    ) -> Result<(), AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(());
        }
        if instance.state == EventState::Stopping {
            self.drop_handover(instance)?;
            return self.stop_children(id, instance);
        }
        let on = SwitchTick {
            id,
            switch,
            controls: self.apply_automation(instance, tick.mixer)?,
        };
        self.read_selection(instance, switch)?;
        // A paused or released event holds what it plays and catches up later.
        let live = instance.nested.children.current.is_some();
        if instance.paused() || (live && instance.key_off) {
            self.drop_unsent(instance)?;
        } else if instance.music.switch.handover.is_none()
            && let Err(error) = self.follow_label(instance, tick, &on)
        {
            keep_playing(instance, error)?;
        }
        if let Err(error) = self.drive_handover(instance, tick, &on) {
            keep_playing(instance, error)?;
            instance.music.switch.refused = true;
            self.drop_unsent(instance)?;
        }
        let current = instance.nested.children.current;
        if let (Some(seconds), Some(child)) = (instance.seek, current) {
            self.set_timeline_position(child, seconds)?;
            instance.seek = None;
        }
        if let Some(child) = current {
            self.project_onto(instance, child, on.controls.0, on.controls.1);
        }
        let held = instance
            .music
            .switch
            .handover
            .as_ref()
            .map_or([None, None], |handover| {
                [handover.bridge, handover.destination]
            });
        for child in held.into_iter().flatten() {
            self.project_onto(instance, child, on.controls.0, on.controls.1);
        }
        Ok(())
    }

    fn selected_label<'a>(
        &self,
        instance: &'a EventInstance,
        switch: &MusicSwitchContainer,
    ) -> Option<&'a str> {
        let (_, definition) = instance.parameter_definition(&switch.parameter)?;
        let ParameterKind::Labeled { labels, .. } = &definition.kind else {
            return None;
        };
        let value = self.parameter_for(instance, &switch.parameter)?;
        labels.get(value as usize).map(String::as_str)
    }

    /// A new selection replaces a move that can still be taken back.
    fn read_selection(
        &mut self,
        instance: &mut EventInstance,
        switch: &MusicSwitchContainer,
    ) -> Result<(), AudioError> {
        let label = self.selected_label(instance, switch);
        let case = label.and_then(|label| switch.cases.iter().position(|case| case.label == label));
        let wanted = label.and_then(|_| switch.slot(case));
        if instance.nested.selection.wanted == wanted && instance.music.switch.wanted == case {
            return Ok(());
        }
        instance.nested.selection.wanted = wanted;
        instance.nested.pending = None;
        instance.error = None;
        let run = &mut instance.music.switch;
        run.wanted = case;
        run.refused = false;
        run.bridge_pending = None;
        self.drop_unsent(instance)
    }

    /// Move the content toward what the label selects, with no move under way.
    fn follow_label(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        on: &SwitchTick<'_>,
    ) -> Result<(), AudioError> {
        let wanted = instance.nested.selection.wanted;
        let live = instance.nested.children.current.is_some();
        if wanted == instance.nested.selection.applied && (live || wanted.is_some()) {
            instance.music.switch.case = instance.music.switch.wanted;
            return Ok(());
        }
        if instance.music.switch.refused {
            return Ok(());
        }
        let Some(event) = wanted.and_then(|slot| on.switch.event_at(slot)) else {
            // No case and no default: the event has nothing to play.
            if live {
                let from = on.switch.label_of(instance.music.switch.case);
                let rule = on.switch.rule_for(from, None);
                self.retire_current(instance, on.switch.fades_of(rule).0)?;
            } else if instance.nested.children.retiring.is_empty() {
                self.finish_parent(on.id, instance);
            }
            return Ok(());
        };
        if live {
            self.plan_handover(instance, tick, on, event)
        } else {
            self.start_with_nothing_playing(instance, tick, on, event)
        }
    }

    /// The first segment follows the event's own start. One after a segment that
    /// ended before its move has nothing to sync with.
    fn start_with_nothing_playing(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        on: &SwitchTick<'_>,
        event: &str,
    ) -> Result<(), AudioError> {
        if instance.nested.selection.applied.is_some() {
            instance.start_at = None;
        }
        let request = ChildRequest {
            event,
            parameters: &on.switch.child.parameters,
            fade: Fade::NONE,
            at: None,
        };
        if !self.reselect_child(on.id, instance, tick, request)? {
            return Ok(());
        }
        instance.nested.selection.applied = instance.nested.selection.wanted;
        instance.music.switch.case = instance.music.switch.wanted;
        let child = instance.nested.children.current.expect("started segment");
        let child = self.instances.get_mut(&child).expect("started segment");
        let seconds = entry_seconds(&child.definition, None, 0.0)?;
        if seconds > 0.0 {
            child.seek = Some(seconds);
            child.timeline = seconds;
        }
        Ok(())
    }

    /// Start the move the rule asks for once its sync point is close. Everything
    /// that can refuse it does so before anything has started.
    fn plan_handover(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        on: &SwitchTick<'_>,
        event: &str,
    ) -> Result<(), AudioError> {
        let switch = on.switch;
        let run = &instance.music.switch;
        let rule = switch.rule_for(switch.label_of(run.case), switch.label_of(run.wanted));
        let case = run.wanted;
        let Some(destination) = resolved(&mut instance.nested.pending, tick, event, "destination")?
        else {
            return Ok(());
        };
        let bridge = match rule.and_then(|rule| switch.rules[rule].bridge.as_deref()) {
            Some(name) => {
                let pending = &mut instance.music.switch.bridge_pending;
                match resolved(pending, tick, name, "bridge")? {
                    Some(definition) => Some((name, definition)),
                    None => return Ok(()),
                }
            }
            None => None,
        };
        let segment = self.playing_segment(instance);
        if !matches!(segment.state, EventState::Playing | EventState::Sustaining)
            || segment.spawned == 0
            || segment.transition.is_some()
        {
            return Ok(());
        }
        let Some(at) = music_boundary(
            segment,
            switch.sync_of(rule),
            Quantization::Immediate,
            tick.audio,
            tick.beat,
        )?
        else {
            return Ok(());
        };
        let lookahead = u64::from(tick.beat.sample_rate()) * LOOKAHEAD_SECONDS;
        if at.dsp_sample().saturating_sub(tick.beat.clock_sample()) > lookahead {
            return Ok(());
        }
        refuse_cycle(instance, &destination)?;
        let marker = rule.and_then(|rule| switch.rules[rule].destination_marker.as_deref());
        let seconds = entry_seconds(&destination, marker, 0.0)
            .map_err(|error| AudioError::InvalidEvent(format!("case '{event}': {error}")))?;
        let bridge_seconds = match &bridge {
            Some((name, definition)) => {
                refuse_cycle(instance, definition)?;
                entry_seconds(definition, None, 0.0).map_err(|error| {
                    AudioError::InvalidEvent(format!("bridge '{name}': {error}"))
                })?
            }
            None => 0.0,
        };
        // Room for the playing segment, and for both held ones if they fail.
        let growth = instance
            .nested
            .children
            .retiring
            .prepare_growth(3, &self.memory)?;
        instance.nested.children.retiring.commit_growth(growth);
        // What comes next replaces this one, so the two do not compete, and a
        // looped segment fits under its own instance limit.
        if let Some(current) = instance.nested.children.current {
            self.concurrency
                .lock()
                .members
                .remove(&ConcurrencyPlayback::Event(current));
        }
        let fade = switch.fades_of(rule).1;
        let parameters = &switch.child.parameters;
        let bridged = bridge.is_some();
        let (first, entry) = match bridge {
            Some((name, definition)) => (
                definition,
                MusicEntry {
                    event: name,
                    seconds: bridge_seconds,
                    fade,
                    at: at.clone(),
                },
            ),
            None => (
                destination,
                MusicEntry {
                    event,
                    seconds,
                    fade,
                    at: at.clone(),
                },
            ),
        };
        let child = self.start_music_child(on.id, instance, first, entry, parameters)?;
        self.project_onto(instance, child, on.controls.0, on.controls.1);
        instance.music.switch.handover = Some(Handover {
            rule,
            slot: instance.nested.selection.wanted.expect("a selected event"),
            case,
            arrival: (!bridged).then(|| at.clone()),
            at,
            bridge: bridged.then_some(child),
            destination: (!bridged).then_some(child),
            seconds,
            stop_sent: false,
            departed: false,
        });
        Ok(())
    }
}
