use super::instance::EventInstance;
use super::runtime::AudioEvents;
use acacia_audio_core::AudioError;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::mixer::control::routing::AudioMixerInternal as _;
use acacia_audio_mixer::config::SendTap;
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_mixer::{event::automation::Automation, event::automation::AutomationTarget};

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
                        .find_bus(instance.bus())
                        .ok_or_else(|| AudioError::InvalidBus(instance.bus().to_owned()))?;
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
                        .find_bus(instance.bus())
                        .ok_or_else(|| AudioError::InvalidBus(instance.bus().to_owned()))?;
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
                AutomationTarget::LayerVolume { .. }
                | AutomationTarget::LayerPlaybackRate { .. }
                | AutomationTarget::BusVolume { .. }
                | AutomationTarget::BusSendLevel { .. }
                | AutomationTarget::BusEffectParam { .. } => {}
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
        let value = self
            .parameter_for(instance, &automation.parameter)
            .expect("validated automation parameter");
        automation.evaluate(value)
    }

    pub fn update_spatial(
        &mut self,
        seconds: f32,
        mut position: impl FnMut(Placement) -> Option<glam::Vec3>,
    ) {
        let listeners = self.concurrency.lock().listeners;
        for instance in self.instances.values_mut() {
            let Some(location) = instance.placement.and_then(&mut position) else {
                instance.builtins = [0.0; 4];
                if instance.placement.is_some() && instance.position.is_some() {
                    instance.state = super::EventState::Stopping;
                    instance.stop_fade = acacia_audio_mixer::voice::fade::Fade::NONE;
                }
                instance.position = None;
                continue;
            };
            instance.position = Some(location);
            let speed = acacia_audio_device::state::velocity_from_delta(
                instance.previous_position,
                location,
                seconds,
            )
            .length();
            instance.previous_position = Some(location);
            instance.builtins =
                spatial_builtins(&listeners, instance.effective_listeners(), location, speed);
        }
        self.refresh_concurrency_members();
    }
}

pub(super) fn spatial_builtins(
    listeners: &acacia_audio_spatial::spatial::listeners::ListenerSet,
    selection: acacia_audio_spatial::spatial::listeners::ListenerSelection,
    location: glam::Vec3,
    speed: f32,
) -> [f32; 4] {
    let mix = listeners.select(selection, location);
    let spatial: acacia_audio_spatial::SpatialParams = acacia_audio_spatial::SpatialParams {
        position: location,
        ..Default::default()
    };
    let Some((_, listener)) = mix.dominant(&spatial) else {
        return [f32::MAX, 0.0, 0.0, speed];
    };
    let pose = listener.state;
    let direction = (location.as_dvec3() - pose.position.as_dvec3()).normalize_or_zero();
    let forward = pose.forward.as_dvec3().normalize_or_zero();
    let right = forward
        .cross(pose.up.as_dvec3().normalize_or_zero())
        .normalize_or_zero();
    let up = right.cross(forward).normalize_or_zero();
    [
        mix.distance(),
        direction
            .dot(right)
            .atan2(direction.dot(forward))
            .to_degrees() as f32,
        direction.dot(up).clamp(-1.0, 1.0).asin().to_degrees() as f32,
        speed,
    ]
}
