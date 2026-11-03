use super::unsupported;
use crate::AudioError;
use crate::event::{AudioEventDefinition, AutomationTarget};

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    for automation in &definition.automation {
        if !automation.shape.is_linear() {
            return Err(unsupported("automation curve shape"));
        }
        if matches!(
            automation.target,
            AutomationTarget::BusVolume { .. }
                | AutomationTarget::BusSendLevel { .. }
                | AutomationTarget::BusEffectParam { .. }
        ) {
            return Err(unsupported("bus automation target"));
        }
    }
    Ok(())
}

pub(crate) fn state_groups() -> Result<(), AudioError> {
    Err(unsupported("audio state group"))
}
