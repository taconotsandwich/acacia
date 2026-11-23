use super::*;
use acacia_audio_device::event::parameter_value::normalize;
use acacia_audio_mixer::{
    event::parameter::ParameterDefinition, event::parameter::ParameterFlags,
    event::parameter::ParameterKind,
};

impl AudioEvents {
    /// Whether this nested instrument passes matching local parameters to its child.
    pub fn inherit_parameters(&self, id: AudioEventId) -> Result<bool, AudioError> {
        let instance = self
            .instance(id)
            .filter(|instance| !instance.released)
            .ok_or_else(|| invalid("unknown or released event"))?;
        if !matches!(instance.definition.instrument, Instrument::Nested { .. }) {
            return Err(invalid(
                "parameter inheritance requires a nested instrument",
            ));
        }
        Ok(instance.nested.inherit_parameters)
    }

    /// Apply inheritance on the next update, before child automation. Globals
    /// remain shared; explicit overrides and read-only child parameters are excluded.
    /// Matching kinds are required, labels map by name, and numeric values clamp
    /// to the child's range. Disabling exposes the child's independently edited
    /// and smoothed base values. An unloaded child's definitions are checked on load.
    pub fn set_inherit_parameters(
        &mut self,
        id: AudioEventId,
        enabled: bool,
    ) -> Result<(), AudioError> {
        self.inherit_parameters(id)?;
        let instance = self.instance(id).expect("validated event");
        if let Some(child) = instance
            .nested
            .children
            .current
            .and_then(|id| self.instance(id))
        {
            validate(instance, &child.definition, enabled)?;
        }
        self.instance_mut(id)?.nested.inherit_parameters = enabled;
        Ok(())
    }
}

fn source_parameter<'a>(
    source: &'a EventInstance,
    child: &ParameterDefinition,
) -> Option<(usize, &'a ParameterDefinition)> {
    let parameters = match &source.definition.instrument {
        Instrument::Nested { parameters, .. } => parameters,
        Instrument::Switch(switch) => &switch.child.parameters,
        Instrument::Playlist(playlist) => &playlist.child.parameters,
        Instrument::MusicSwitch(switch) => &switch.child.parameters,
        Instrument::Dialogue(dialogue) => &dialogue.child.parameters,
        _ => return None,
    };
    if child
        .flags
        .intersects(ParameterFlags::GLOBAL | ParameterFlags::OWNER | ParameterFlags::READ_ONLY)
        || parameters.contains_key(&child.name)
    {
        return None;
    }
    source
        .parameter_definition(&child.name)
        .filter(|(_, parameter)| {
            !parameter
                .flags
                .intersects(ParameterFlags::GLOBAL | ParameterFlags::OWNER)
        })
}

pub(in crate::event) fn validate(
    source: &EventInstance,
    child: &AudioEventDefinition,
    enabled: bool,
) -> Result<(), AudioError> {
    if !enabled {
        return Ok(());
    }
    for parameter in &child.parameters {
        let Some((_, parent)) = source_parameter(source, parameter) else {
            continue;
        };
        let compatible = match (&parent.kind, &parameter.kind) {
            (ParameterKind::Continuous { .. }, ParameterKind::Continuous { .. })
            | (ParameterKind::Discrete { .. }, ParameterKind::Discrete { .. }) => true,
            (
                ParameterKind::Labeled { labels: parent, .. },
                ParameterKind::Labeled { labels: child, .. },
            ) => parent.iter().all(|label| child.contains(label)),
            _ => false,
        };
        if !compatible {
            return Err(AudioError::InvalidEvent(format!(
                "inherited parameter '{}': kinds or labels do not match the child",
                parameter.name
            )));
        }
    }
    Ok(())
}

pub(in crate::event) fn apply(source: &EventInstance, child: &mut EventInstance) {
    if !source.nested.inherit_parameters {
        child.nested.inherited_parameters.fill(None);
        return;
    }
    debug_assert_eq!(
        child.nested.inherited_parameters.len(),
        child.definition.parameters.len()
    );
    for (parameter, inherited) in child
        .definition
        .parameters
        .iter()
        .zip(&mut child.nested.inherited_parameters)
    {
        *inherited = source_parameter(source, parameter).map(|(index, parent)| {
            // Use the effective parent value once; the child's velocity belongs
            // only to its base value and must not smooth inheritance a second time.
            let value = source.local_parameter(index);
            match (&parent.kind, &parameter.kind) {
                (
                    ParameterKind::Labeled { labels: parent, .. },
                    ParameterKind::Labeled { labels: child, .. },
                ) => child
                    .iter()
                    .position(|label| label == &parent[value as usize])
                    .expect("validated inherited label") as f32,
                _ => normalize(&parameter.kind, value).expect("finite effective parent parameter"),
            }
        });
    }
}
