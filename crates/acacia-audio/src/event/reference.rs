use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::parameter_value::{ParameterValue, invalid};
use super::{
    AudioEventDefinition, AudioEventId, AudioEvents, EventCommand, EventInstance, Instrument,
    ParameterFlags,
};
use crate::{AudioError, Quantization};

/// How many levels of events the runtime nests, the outermost included.
pub const MAX_EVENT_NESTING: usize = 16;

/// Why the runtime refuses to start an event under another: it is one of the
/// events above, or it would nest deeper than [`MAX_EVENT_NESTING`].
const REFUSED_NESTING: &str = "event reference cycle or depth greater than sixteen";

pub(super) fn validate_overrides(parameters: &BTreeMap<String, f32>) -> Result<(), AudioError> {
    if parameters.len() > 64
        || parameters
            .iter()
            .any(|(name, value)| name.is_empty() || !value.is_finite())
    {
        return Err(invalid(
            "event overrides require at most 64 named finite values",
        ));
    }
    Ok(())
}

/// Refuse to nest an event under itself.
pub(super) fn refuse_cycle(
    source: &EventInstance,
    definition: &Arc<AudioEventDefinition>,
) -> Result<(), AudioError> {
    if Arc::ptr_eq(definition, &source.definition)
        || source
            .nested
            .ancestors
            .iter()
            .any(|ancestor| Arc::ptr_eq(ancestor, definition))
    {
        return Err(invalid(REFUSED_NESTING));
    }
    Ok(())
}

impl AudioEventDefinition {
    /// Whether an event that starts this one may set its parameter `name` to
    /// `value`. A start that may not is refused, so nothing plays.
    pub fn validate_override(&self, name: &str, value: f32) -> Result<(), AudioError> {
        let parameter = self
            .parameters
            .iter()
            .find(|parameter| parameter.name == name)
            .ok_or_else(|| invalid("unknown event parameter override"))?;
        if parameter
            .flags
            .intersects(ParameterFlags::GLOBAL | ParameterFlags::OWNER)
        {
            return Err(invalid("event parameter overrides must be local"));
        }
        ParameterValue::new(parameter).set(parameter, value)
    }

    /// The references that playing this event nests under it, clips among
    /// them. A stop or a parameter reaches only what already runs, and a
    /// transition hands over to its destination, so the runtime holds none of
    /// those to its nesting rule.
    pub fn started_references(&self) -> Vec<String> {
        let starts = |command: &EventCommand| matches!(command, EventCommand::StartEvent { .. });
        let mut started = self.clone();
        started.effects.clear();
        started.timeline.transitions.clear();
        started
            .timeline
            .actions
            .retain(|action| starts(&action.command));
        match &mut started.instrument {
            Instrument::Command { command } if !starts(command) => {
                started.instrument = Instrument::Programmer {
                    name: String::new(),
                };
            }
            Instrument::MusicSwitch(music) => music.rules.clear(),
            _ => {}
        }
        started.asset_references().map(str::to_owned).collect()
    }

    /// Refuse what the runtime refuses to start under this event: an event
    /// that comes back to one above it, or more than [`MAX_EVENT_NESTING`]
    /// levels. The events it starts are other documents: `load` finds the one
    /// a reference names, with what identifies it however it is named, and
    /// one it does not find starts nothing further. `own` identifies this one.
    pub fn validate_nesting(
        &self,
        own: &str,
        load: impl FnMut(&str) -> Option<(String, AudioEventDefinition)>,
    ) -> Result<(), AudioError> {
        let mut walk = Walk {
            load,
            path: vec![own.to_owned()],
            levels: HashMap::new(),
        };
        let refused = |detail: String| {
            AudioError::InvalidEvent(format!("instrument: {REFUSED_NESTING}: {detail}"))
        };
        match walk.levels_under(self) {
            Err(cycle) => Err(refused(cycle.join(" starts "))),
            Ok(levels) if levels + 1 > MAX_EVENT_NESTING => Err(refused(format!(
                "{own} nests {} levels of events",
                levels + 1
            ))),
            Ok(_) => Ok(()),
        }
    }

    /// Refuse a stinger or dialogue line that names an asset other than an
    /// event. The runtime starts either as an event, and finds out only when
    /// it comes up. `is_event` says whether the asset a reference names is an
    /// event, and `None` when it cannot tell, which leaves the reference to the
    /// checks of references.
    pub fn validate_event_targets(
        &self,
        is_event: impl Fn(&str) -> Option<bool>,
    ) -> Result<(), AudioError> {
        let instrument_stingers = match &self.instrument {
            Instrument::Playlist(playlist) => Some(&playlist.stingers),
            Instrument::MusicSwitch(music) => Some(&music.stingers),
            _ => None,
        };
        let mut targets = Vec::new();
        for (holder, table) in [
            ("timeline", Some(&self.timeline.stingers)),
            ("instrument", instrument_stingers),
        ] {
            let Some(table) = table else {
                continue;
            };
            for (index, stinger) in table.entries.iter().enumerate() {
                let field = format!("{holder}.stingers.entries[{index}].event");
                targets.push((field, stinger.event.as_str(), "a stinger"));
            }
        }
        if let Instrument::Dialogue(dialogue) = &self.instrument {
            for (index, entry) in dialogue.entries.iter().enumerate() {
                let field = format!("instrument.entries[{index}].event");
                targets.push((field, entry.event.as_str(), "a dialogue line"));
            }
            if let Some(fallback) = &dialogue.fallback {
                let field = "instrument.fallback".to_owned();
                targets.push((field, fallback.as_str(), "a dialogue line"));
            }
        }
        match targets
            .into_iter()
            .find(|(_, reference, _)| is_event(reference) == Some(false))
        {
            Some((field, reference, slot)) => Err(AudioError::InvalidEvent(format!(
                "{field}: '{reference}' is not an event: it does not read as an audio event, and {slot} plays only an event"
            ))),
            None => Ok(()),
        }
    }
}

struct Walk<L> {
    load: L,
    /// The events from the first down to the one being walked.
    path: Vec<String>,
    /// How many levels each finished event nests below it, so an event two
    /// others start is walked once.
    levels: HashMap<String, usize>,
}

impl<L: FnMut(&str) -> Option<(String, AudioEventDefinition)>> Walk<L> {
    /// How many levels `event` nests below it, or the path of a cycle.
    fn levels_under(&mut self, event: &AudioEventDefinition) -> Result<usize, Vec<String>> {
        let mut deepest = 0;
        for reference in event.started_references() {
            let Some((identity, child)) = (self.load)(&reference) else {
                continue;
            };
            if self.path.contains(&identity) {
                let mut cycle = std::mem::take(&mut self.path);
                cycle.push(identity);
                return Err(cycle);
            }
            let levels = match self.levels.get(&identity) {
                Some(levels) => *levels,
                None => {
                    self.path.push(identity.clone());
                    let levels = self.levels_under(&child)?;
                    self.path.pop();
                    self.levels.insert(identity, levels);
                    levels
                }
            };
            deepest = deepest.max(levels + 1);
        }
        Ok(deepest)
    }
}

impl AudioEvents {
    pub(super) fn start_referenced(
        &mut self,
        source: &EventInstance,
        definition: Arc<AudioEventDefinition>,
        reference: &str,
        parameters: &BTreeMap<String, f32>,
        start_at: Option<crate::ScheduledTime>,
    ) -> Result<AudioEventId, AudioError> {
        refuse_cycle(source, &definition)?;
        self.start_reference(source, definition, reference, parameters, start_at)
    }

    /// `start_referenced` without the cycle check, for a transition that hands
    /// over to the event it may have come from. Nothing nests under the source
    /// here, so depth stays bounded and only a cycle-free caller may use it.
    pub(super) fn start_reference(
        &mut self,
        source: &EventInstance,
        definition: Arc<AudioEventDefinition>,
        reference: &str,
        parameters: &BTreeMap<String, f32>,
        start_at: Option<crate::ScheduledTime>,
    ) -> Result<AudioEventId, AudioError> {
        // The child nests below the source, which nests below its ancestors.
        if source.nested.ancestors.len() + 2 > MAX_EVENT_NESTING {
            return Err(invalid(REFUSED_NESTING));
        }
        definition.validate()?;
        super::nested::parameters::validate(source, &definition, source.nested.inherit_parameters)?;
        for (name, value) in parameters {
            definition.validate_override(name, *value)?;
        }
        let prepared = super::nested::storage::PreparedReference::new(
            source,
            &definition,
            reference,
            &self.memory,
        )?;
        let new_globals = crate::memory::buffer::DspBuffer::try_from_fn(
            definition.parameters.len(),
            &self.memory,
            |index| {
                let parameter = &definition.parameters[index];
                Ok(parameter
                    .flags
                    .intersects(ParameterFlags::GLOBAL | ParameterFlags::OWNER)
                    && !self.globals.contains_key(&parameter.name))
            },
        )?;
        let child = self.create(Arc::clone(&definition))?;
        prepared.install(
            &mut self
                .instances
                .get_mut(&child)
                .expect("created child")
                .nested,
        );
        self.set_concurrency_owner(child, source.concurrency_owner)?;
        for (name, value) in parameters {
            self.set_parameter(child, name, *value)?;
        }
        if matches!(
            source.definition.instrument,
            super::Instrument::Nested { .. }
        ) {
            let time_stretch = self.effective_time_stretch(source);
            let child = self.instances.get_mut(&child).expect("created child");
            super::nested::parameters::apply(source, child);
            child.inherited = super::nested::InheritedControls {
                listeners: source.listener_override(),
                ducking: source.ducking_envelope(self.concurrency.lock().clock.current_samples()),
                volume: (f64::from(source.volume) * f64::from(source.inherited.volume))
                    .min(f64::from(f32::MAX)) as f32,
                playback_rate: (source.playback_rate * source.inherited.playback_rate)
                    .clamp(1.0 / 16.0, 4.0),
                paused: source.paused(),
                tempo: time_stretch.tempo,
                transpose_semitones: time_stretch.transpose_semitones,
                placement: source.inherited.placement.or(source.placement),
            };
            child.position = source.position;
            child.refresh_listener_builtins(&self.concurrency.lock().listeners, source.builtins[3]);
        }
        if let Err(error) = self.start_with_residency(
            child,
            source.requested_start.unwrap_or(Quantization::Immediate),
            &source.bank_leases,
        ) {
            self.instances.remove(&child);
            for (parameter, created) in definition.parameters.iter().zip(new_globals.iter()) {
                if *created {
                    self.globals.remove(&parameter.name);
                }
            }
            return Err(error);
        }
        let child_instance = self
            .instances
            .get_mut(&child)
            .expect("created referenced event");
        child_instance.start_at = start_at;
        Ok(child)
    }
}

#[cfg(test)]
#[path = "../tests/event/reference.rs"]
mod tests;
