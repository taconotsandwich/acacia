use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use acacia_audio_event_model::command::EventCommandInternal as _;
use std::sync::Arc;

use acacia_loader::HandleState;

use super::tick::EventTick;
use super::{AudioEvents, EventInstance, EventState};
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::parameter_value::{ParameterValue, invalid};
use acacia_audio_event_model::{AudioEventDefinition, EventCommand};
use acacia_audio_mixer::event::parameter::ParameterFlags;

impl AudioEvents {
    pub(super) fn update_command_instrument(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        command: &EventCommand,
    ) -> Result<(), AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(());
        }
        if instance.state == EventState::Stopping || instance.key_off {
            self.finish_instance(id, instance);
            return Ok(());
        }
        if instance.paused() {
            return Ok(());
        }
        let definition = if let Some(path) = command.event() {
            if instance.nested.pending.is_none() {
                instance.nested.pending = Some((tick.resolve_event)(path)?);
            }
            let handle = instance
                .nested
                .pending
                .as_ref()
                .expect("command event handle");
            if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
                return Err(AudioError::InvalidEvent(handle.error().map_or_else(
                    || "command event asset is missing".into(),
                    |error| error.to_string(),
                )));
            }
            let Some(definition) = handle.get() else {
                return Ok(());
            };
            Some(definition)
        } else {
            None
        };
        if !matches!(command, EventCommand::StartEvent { .. }) {
            let start = instance.scheduled_start(tick.audio, tick.beat)?;
            instance.start_at = Some(start.clone());
            if start.dsp_sample() > tick.beat.clock_sample() {
                return Ok(());
            }
        }
        self.execute_event_command(instance, command, definition, instance.start_at.clone())?;
        if let Some(at) = &instance.start_at {
            at.trigger();
        }
        self.finish_instance(id, instance);
        Ok(())
    }

    pub(super) fn execute_event_command(
        &mut self,
        instance: &mut EventInstance,
        command: &EventCommand,
        definition: Option<Arc<AudioEventDefinition>>,
        start_at: Option<acacia_audio_clock::ScheduledTime>,
    ) -> Result<(), AudioError> {
        if let EventCommand::StartEvent { event, parameters } = command {
            let launched = self.start_referenced(
                instance,
                definition.expect("resolved event"),
                event,
                parameters,
                start_at,
            )?;
            self.instances
                .get_mut(&launched)
                .expect("launched event")
                .auto_release = true;
        } else {
            match command {
                EventCommand::StopEvent { fade, .. } => {
                    let definition = definition.expect("resolved event");
                    for target in self
                        .instances
                        .values_mut()
                        .chain(std::iter::once(&mut *instance))
                    {
                        if Arc::ptr_eq(&target.definition, &definition)
                            && target.state != EventState::Stopped
                        {
                            target.state = EventState::Stopping;
                            target.stop_fade = *fade;
                            target.reset_parameters();
                        }
                    }
                }
                EventCommand::SetParameter {
                    parameter, value, ..
                } => {
                    let definition = definition.expect("resolved event");
                    let (index, parameter) = definition
                        .parameters
                        .iter()
                        .enumerate()
                        .find(|(_, item)| &item.name == parameter)
                        .ok_or_else(|| invalid("unknown command target parameter"))?;
                    ParameterValue::new(parameter).set(parameter, *value)?;
                    if parameter.flags.contains(ParameterFlags::GLOBAL) {
                        self.set_global_parameter(&parameter.name, *value)?;
                    } else if parameter.flags.contains(ParameterFlags::OWNER) {
                        self.set_instance_owner_parameter(
                            instance.concurrency_owner,
                            &parameter.name,
                            *value,
                        )?;
                    } else {
                        for target in self
                            .instances
                            .values_mut()
                            .chain(std::iter::once(&mut *instance))
                        {
                            if Arc::ptr_eq(&target.definition, &definition) {
                                target.parameters[index].set(parameter, *value)?;
                            }
                        }
                    }
                }
                EventCommand::SetGlobalParameter { parameter, value } => {
                    self.set_global_parameter(parameter, *value)?;
                }
                EventCommand::StartEvent { .. } => unreachable!(),
            }
        }
        Ok(())
    }

    pub(super) fn store_updated(&mut self, id: AudioEventId, mut instance: EventInstance) {
        self.update_concurrency_member(id, &mut instance);
        if (instance.released || instance.auto_release) && instance.state == EventState::Stopped {
            if instance.auto_release {
                self.retired_definitions
                    .insert_reserved(id, instance.definition);
            }
        } else {
            self.instances.insert_reserved(id, instance);
        }
    }
}
