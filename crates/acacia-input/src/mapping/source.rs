use super::blocking::control_paths;
use super::control::{masked_control_value, resolve_composite_with, ControlValues};
use super::{ActionMapSet, Binding, BindingSource};
use crate::hash::HashMap;
use crate::processor::apply_chain;
use crate::types::ActionValue;

#[derive(Clone)]
pub(crate) struct BindingSample {
    pub index: usize,
    frame_delta: f64,
    values: HashMap<String, ActionValue>,
}

pub(super) fn capture_source(
    index: usize,
    binding: &Binding,
    controls: &ControlValues<'_>,
    frame_delta: f64,
) -> BindingSample {
    let values = control_paths(&binding.source)
        .into_iter()
        .map(|path| {
            let value = if controls.blocked.contains(path) {
                ActionValue::None
            } else {
                super::resolve_control_value(path, controls.raw_state, controls.interner)
            };
            (path.to_owned(), value)
        })
        .collect();
    BindingSample {
        index,
        frame_delta,
        values,
    }
}

pub(super) struct SourceEvaluation {
    pub changed: bool,
    pub value: ActionValue,
}

pub(super) fn evaluate_sources(
    maps: &ActionMapSet,
    bindings: &[Binding],
    samples: &[BindingSample],
    controls: &ControlValues<'_>,
) -> SourceEvaluation {
    let scheme = maps.active_scheme.as_deref().unwrap_or("");
    let mut result = SourceEvaluation {
        changed: false,
        value: ActionValue::None,
    };
    for sample in samples {
        let Some(binding) = bindings
            .get(sample.index)
            .filter(|binding| binding.scheme.is_empty() || binding.scheme == scheme)
        else {
            result.changed = true;
            continue;
        };
        if controls.unavailable(&binding.source) {
            result.changed = true;
            continue;
        }
        result.changed |= sample
            .values
            .keys()
            .any(|path| controls.blocked.contains(path));
        let read = |path: &str| {
            masked_control_value(path, controls.blocked, |path| {
                sample.values.get(path).cloned().unwrap_or_default()
            })
        };
        let raw = match &binding.source {
            BindingSource::Simple { path } => read(path),
            BindingSource::Composite(composite) => resolve_composite_with(composite, read),
        };
        let value = maps.normalize_action_value(apply_chain(
            &binding.processors,
            maps.normalize_action_value(raw),
            sample.frame_delta,
        ));
        if (value.as_bool() && !result.value.as_bool())
            || (value.as_bool() == result.value.as_bool()
                && value.as_f32().abs() > result.value.as_f32().abs())
        {
            result.value = value;
        }
    }
    result
}
