use super::candidates::{BindingInput, ControlValues};
use super::{ActionMapSet, Binding, BindingSource};
use crate::devices::SourceAssignment;
use crate::hash::HashMap;
use crate::processor::apply_chain;
use crate::types::InputValue;

#[derive(Clone)]
pub(crate) struct BindingSample {
    pub index: usize,
    source: BindingSource,
    frame_delta: f64,
    devices: Vec<SourceAssignment>,
    values: HashMap<String, InputValue>,
    path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum BindingSourceKey {
    Binding {
        index: usize,
        devices: Vec<SourceAssignment>,
    },
    Provider,
}

impl BindingSample {
    pub fn key(&self) -> BindingSourceKey {
        BindingSourceKey::Binding {
            index: self.index,
            devices: self.devices.clone(),
        }
    }
}

pub(super) fn capture_source(
    index: usize,
    input: &BindingInput,
    source: &BindingSource,
    frame_delta: f64,
) -> BindingSample {
    BindingSample {
        index,
        source: source.clone(),
        frame_delta,
        devices: input.devices.clone(),
        values: input.captured_values(),
        path: input.path.clone(),
    }
}

/// The value the binding gives its action from `input`.
pub(super) fn binding_value(
    maps: &ActionMapSet,
    binding: &Binding,
    input: &BindingInput,
    frame_delta: f64,
) -> InputValue {
    maps.normalize_action_value(apply_chain(
        &binding.processors,
        maps.normalize_action_value(input.source(&binding.source)),
        frame_delta,
    ))
}

pub(super) struct SourceEvaluation {
    pub changed: bool,
    pub value: InputValue,
    pub device: Option<crate::InputDeviceId>,
}

pub(super) fn evaluate_sources(
    maps: &ActionMapSet,
    active_scheme: Option<&str>,
    bindings: &[Binding],
    samples: &[BindingSample],
    controls: &ControlValues<'_>,
) -> SourceEvaluation {
    let scheme = active_scheme.unwrap_or("");
    let mut result = SourceEvaluation {
        changed: false,
        value: InputValue::None,
        device: None,
    };
    for sample in samples {
        let Some(binding) = bindings
            .get(sample.index)
            .filter(|binding| binding.scheme.is_empty() || binding.scheme == scheme)
        else {
            result.changed = true;
            continue;
        };
        if sample.source != binding.source {
            result.changed = true;
            continue;
        }
        let input = controls.retained_input(&sample.values, &sample.devices, sample.path.as_deref());
        if input.unavailable(&binding.source) {
            result.changed = true;
            continue;
        }
        result.changed |= input.changed_from_capture();
        let value = binding_value(maps, binding, &input, sample.frame_delta);
        if (value.as_bool() && !result.value.as_bool())
            || (value.as_bool() == result.value.as_bool() && value.as_f32().abs() > result.value.as_f32().abs())
        {
            result.device = input.source_device(controls, value.as_bool());
            result.value = value;
        }
    }
    result
}
