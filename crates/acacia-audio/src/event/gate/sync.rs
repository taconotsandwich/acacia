use super::unsupported;
use crate::AudioError;
use crate::event::{AudioEventDefinition, AutomationTarget, ParameterFlags};

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    if definition
        .parameters
        .iter()
        .any(|parameter| parameter.flags.contains(ParameterFlags::OWNER))
    {
        return Err(unsupported("owner parameter scope"));
    }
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
