use super::*;
use crate::control::effect_control::EffectControlInternal as _;
use acacia_audio_clock::EffectHandle;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::dsp::chain::preparation::PreparedEffectInternal;

impl<H: ControlHost> AudioMixer<H> {
    test_access! {
        pub(crate) fn set_effect(
            &mut self,
            bus: BusId,
            slot: usize,
            config: Option<&DspEffectConfig>,
        ) -> Result<(), AudioError> {
            self.bus_index(bus)?;
            if slot >= MAX_EFFECTS {
                return Err(invalid("slot", "effect slot must be in 0..8"));
            }
            let effect = config
                .map(|config| {
                    config.build(
                        self.resources.limits.max_frames,
                        self.resources.limits.out_channels,
                        self.resources.sample_rate,
                        &self.memory,
                    )
                })
                .transpose()?;
            self.install_effect(bus, slot, effect, config)
        }
    }

    /// Hand `effect` to the render thread in `slot`, or empty the slot with
    /// None, and mirror it here. Active snapshot overrides reach the effect
    /// before it leaves; `config` is the one it was built from, if any. The
    /// caller has checked the slot index.
    pub(super) fn install_effect(
        &mut self,
        bus: BusId,
        slot: usize,
        mut effect: Option<Box<dyn DspEffect>>,
        config: Option<&DspEffectConfig>,
    ) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if let Some(key) = effect.as_ref().and_then(|effect| effect.sidechain()) {
            self.bus_index(key)?;
        }
        let mut mirror = effect
            .as_ref()
            .map(|effect| EffectControl::from_effect(effect.as_ref(), &self.memory))
            .transpose()?;
        if let (Some(effect), Some(mirror)) = (effect.as_mut(), mirror.as_mut()) {
            for (param, base) in mirror.values.iter().enumerate() {
                let Some(base) = base.float() else { continue };
                let value = self.snapshot_effect_value(bus, slot, param, base);
                effect.set_param(param, value.into());
                if value != base {
                    mirror.snapshot_values[param] = Some(
                        effect
                            .param(param)
                            .and_then(|value| value.float())
                            .unwrap_or(value),
                    );
                }
            }
        }
        self.sender.send(AudioCommand::SetBusEffect {
            bus,
            slot,
            effect: effect
                .map(|effect| match config {
                    Some(config) => acacia_audio_mixer::dsp::chain::PreparedEffect::configured(
                        effect,
                        config,
                        self.resources.limits,
                        self.resources.sample_rate,
                        &self.memory,
                    ),
                    None => {
                        acacia_audio_mixer::dsp::chain::PreparedEffect::new(effect, &self.memory)
                    }
                })
                .transpose()?,
            bypass: false,
        })?;
        self.buses[index]
            .effect_order
            .install(slot, mirror.is_some());
        if let Some(previous) = &self.buses[index].effects[slot] {
            let kind = previous.kind;
            acacia_audio_voice::voice::effect_modulation::retire_effect(
                &mut self.buses[index].modulators,
                slot,
                kind,
                |value| value.definition.target,
            );
        }
        self.buses[index].effects[slot] = mirror;
        #[cfg(feature = "convolution")]
        self.queue_impulse_response(bus, slot, config);
        #[cfg(not(feature = "convolution"))]
        let _ = config;
        Ok(())
    }

    pub fn set_effect_param<'a>(
        &mut self,
        handle: EffectHandle,
        index: usize,
        value: impl Into<acacia_audio_effects::dsp::DspValue<'a>>,
    ) -> Result<(), AudioError> {
        let (bus, slot) = self.validate_effect_handle(handle)?;
        let bus_index = self.bus_index(bus)?;
        let value = self.buses[bus_index].effects[slot]
            .as_ref()
            .expect("validated effect")
            .clamp_value(index, value.into())?
            .prepare(&self.memory)?;
        let effective = if let Some(base) = value.float() {
            self.clamp_effect_value(
                bus,
                slot,
                index,
                self.snapshot_effect_value(bus, slot, index, base),
            )?
            .into()
        } else {
            value.clone()
        };
        let snapshot_value = effective.float();
        self.sender.send(AudioCommand::SetBusEffectParam {
            bus,
            slot,
            index,
            value: effective,
        })?;
        self.buses[bus_index].effects[slot]
            .as_mut()
            .expect("validated effect slot")
            .values[index] = value;
        let effect = self.buses[bus_index].effects[slot]
            .as_mut()
            .expect("validated effect slot");
        if effect.snapshot_values[index].is_some() {
            effect.snapshot_values[index] = snapshot_value;
        }
        Ok(())
    }

    pub fn set_effect_sidechain(
        &mut self,
        handle: EffectHandle,
        key: Option<BusId>,
    ) -> Result<(), AudioError> {
        let (bus, slot) = self.validate_effect_handle(handle)?;
        if let Some(key) = key {
            self.bus_index(key)?;
        }
        let index = self.bus_index(bus)?;
        let effect = self.buses[index].effects[slot]
            .as_ref()
            .expect("validated effect");
        if effect.kind != DspEffectKind::MultibandDynamics {
            return Err(invalid(
                "effect sidechain",
                "external detector requires multiband dynamics",
            ));
        }
        self.sender.send(AudioCommand::SetEffectSidechain {
            target: handle.target,
            slot,
            key,
        })?;
        let effect = self.buses[index].effects[slot]
            .as_mut()
            .expect("validated effect");
        effect.update_sidechain(key, self.resources.limits.max_frames);
        Ok(())
    }

    pub fn set_effect_bypass(
        &mut self,
        handle: EffectHandle,
        bypass: bool,
    ) -> Result<(), AudioError> {
        let (bus, slot) = self.validate_effect_handle(handle)?;
        let bus_index = self.bus_index(bus)?;
        let effect = self.buses[bus_index]
            .effects
            .get_mut(slot)
            .and_then(Option::as_mut)
            .ok_or_else(|| invalid("slot", "no effect in slot"))?;
        self.sender
            .send(AudioCommand::SetBusEffectBypass { bus, slot, bypass })?;
        effect.bypass = bypass;
        Ok(())
    }
}
