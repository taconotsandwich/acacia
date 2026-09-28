use super::instance::EventInstance;
use super::runtime::AudioEvents;
use super::{Automation, AutomationTarget, BuiltinParameter, ParameterFlags};
use crate::config::SendTap;
use crate::{AudioError, AudioMixer, Placement};

impl AudioEvents {
    pub(super) fn apply_automation(
        &self,
        instance: &EventInstance,
        mixer: &mut AudioMixer,
    ) -> Result<(f32, f32), AudioError> {
        let mut volume = instance.volume;
        let mut playback_rate = instance.playback_rate;
        for automation in &instance.definition.automation {
            let value = self.evaluate_automation(instance, automation);
            match &automation.target {
                AutomationTarget::Volume => volume *= value.max(0.0),
                AutomationTarget::PlaybackRate => playback_rate *= value.max(1.0 / 16.0),
                AutomationTarget::Transposition => {}
                AutomationTarget::EffectParam { slot, index } => {
                    let bus = mixer
                        .find_bus(&instance.definition.bus)
                        .ok_or_else(|| AudioError::InvalidBus(instance.definition.bus.clone()))?;
                    let current = mixer
                        .bus(bus)
                        .and_then(|b| b.effects.get(*slot as usize))
                        .and_then(Option::as_ref)
                        .and_then(|e| e.values.get(*index as usize))
                        .and_then(|value| value.float());
                    if current != Some(value) {
                        let handle = mixer.effect_handle(bus, *slot as usize).ok_or(
                            AudioError::InvalidParameter {
                                name: "effect",
                                reason: "automation target slot is empty",
                            },
                        )?;
                        mixer.set_effect_param(handle, *index as usize, value)?;
                    }
                }
                AutomationTarget::SendLevel { target_bus } => {
                    let source = mixer
                        .find_bus(&instance.definition.bus)
                        .ok_or_else(|| AudioError::InvalidBus(instance.definition.bus.clone()))?;
                    let target = mixer
                        .find_bus(target_bus)
                        .ok_or_else(|| AudioError::InvalidBus(target_bus.clone()))?;
                    let send = mixer.get_send(source, target);
                    if send.is_none_or(|(level, _)| level != value) {
                        mixer.set_send(
                            source,
                            target,
                            value,
                            send.map_or(SendTap::PostFader, |(_, tap)| tap),
                        )?;
                    }
                }
            }
        }
        Ok((
            (f64::from(volume) * f64::from(instance.inherited.volume)).min(f64::from(f32::MAX))
                as f32,
            (playback_rate * instance.inherited.playback_rate).clamp(1.0 / 16.0, 4.0),
        ))
    }

    pub(super) fn evaluate_automation(
        &self,
        instance: &EventInstance,
        automation: &Automation,
    ) -> f32 {
        let value = if let Some((index, definition)) =
            instance.parameter_definition(&automation.parameter)
        {
            if definition.flags.contains(ParameterFlags::GLOBAL) {
                self.global_parameter(&automation.parameter)
                    .unwrap_or_default()
            } else {
                instance.parameters[index].read(&definition.kind)
            }
        } else {
            let index = BuiltinParameter::ALL
                .iter()
                .position(|p| p.name() == automation.parameter)
                .expect("validated automation parameter");
            instance.builtins[index]
        };
        automation.evaluate(value)
    }

    pub fn update_spatial(
        &mut self,
        listener: &crate::spatial::ListenerState,
        seconds: f32,
        mut position: impl FnMut(Placement) -> Option<glam::Vec3>,
    ) {
        self.listener_position = listener.position;
        for instance in self.instances.values_mut() {
            let Some(location) = instance.placement.and_then(&mut position) else {
                instance.builtins = [0.0; 4];
                if instance.placement.is_some() && instance.position.is_some() {
                    instance.state = super::EventState::Stopping;
                    instance.stop_fade = crate::Fade::NONE;
                }
                instance.position = None;
                continue;
            };
            instance.position = Some(location);
            let delta = location - listener.position;
            let forward = listener.forward.normalize_or_zero();
            let right = forward.cross(listener.up).normalize_or_zero();
            let up = right.cross(forward).normalize_or_zero();
            let direction = delta.normalize_or_zero();
            let speed =
                crate::state::velocity_from_delta(instance.previous_position, location, seconds)
                    .length();
            instance.previous_position = Some(location);
            instance.builtins = [
                delta.length(),
                direction
                    .dot(right)
                    .atan2(direction.dot(forward))
                    .to_degrees(),
                direction.dot(up).clamp(-1.0, 1.0).asin().to_degrees(),
                speed,
            ];
        }
    }
}
