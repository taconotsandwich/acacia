use super::*;

impl AudioEvents {
    /// Whether this nested instrument routes its child through its effective bus.
    pub fn inherit_bus(&self, id: AudioEventId) -> Result<bool, AudioError> {
        let instance = self
            .instance(id)
            .filter(|instance| !instance.released)
            .ok_or_else(|| invalid("unknown or released event"))?;
        if !matches!(instance.definition.instrument, Instrument::Nested { .. }) {
            return Err(invalid("bus inheritance requires a nested instrument"));
        }
        Ok(instance.nested.inherit_bus)
    }

    /// Choose child routing before starting or after stopping the parent. The
    /// selection survives restarts; effects, sends and timeline remain the child's.
    pub fn set_inherit_bus(&mut self, id: AudioEventId, enabled: bool) -> Result<(), AudioError> {
        self.inherit_bus(id)?;
        let instance = self.instance_mut(id)?;
        if !matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Err(invalid(
                "change bus inheritance before starting or after stopping",
            ));
        }
        instance.nested.inherit_bus = enabled;
        Ok(())
    }
}
