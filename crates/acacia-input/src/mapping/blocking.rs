use super::{ActionMapSet, BindingSource, CompositeBinding};
use crate::context::{ContextStack, InputBlocking};
use crate::hash::HashSet;

#[derive(Clone)]
pub(crate) struct MapResolution {
    pub name: String,
    pub blocked_controls: HashSet<String>,
}

pub(crate) fn context_maps(maps: &ActionMapSet, contexts: &ContextStack) -> Vec<MapResolution> {
    let mut result = Vec::new();
    let mut blocked = HashSet::default();
    let mut seen = HashSet::default();
    let scheme = maps.active_scheme.as_deref().unwrap_or("");
    for context in contexts.iter() {
        let name = &context.descriptor.map;
        if seen.insert(name.clone()) {
            result.push(MapResolution {
                name: name.clone(),
                blocked_controls: blocked.clone(),
            });
        }
        if context.descriptor.blocking == InputBlocking::BoundControls {
            if let Some(map) = maps.maps.get(name) {
                for binding in map.bindings.values().flatten() {
                    if binding.scheme.is_empty() || binding.scheme == scheme {
                        blocked.extend(
                            control_paths(&binding.source)
                                .into_iter()
                                .map(str::to_owned),
                        );
                    }
                }
            }
        }
        if context.descriptor.blocking == InputBlocking::All {
            return result;
        }
    }
    let mut defaults = maps
        .maps
        .values()
        .filter(|map| map.default)
        .collect::<Vec<_>>();
    defaults.sort_by(|left, right| left.name.cmp(&right.name));
    for map in defaults {
        if seen.insert(map.name.clone()) {
            result.push(MapResolution {
                name: map.name.clone(),
                blocked_controls: blocked.clone(),
            });
        }
    }
    result
}

pub(super) fn control_paths(source: &BindingSource) -> Vec<&str> {
    let paths: Vec<&str> = match source {
        BindingSource::Simple { path } => vec![path],
        BindingSource::Composite(composite) => match composite {
            CompositeBinding::Wasd => vec!["Keyboard/W", "Keyboard/S", "Keyboard/A", "Keyboard/D"],
            CompositeBinding::ArrowKeys => vec![
                "Keyboard/ArrowUp",
                "Keyboard/ArrowDown",
                "Keyboard/ArrowLeft",
                "Keyboard/ArrowRight",
            ],
            CompositeBinding::DpadButtons => vec![
                "Gamepad/DpadUp",
                "Gamepad/DpadDown",
                "Gamepad/DpadLeft",
                "Gamepad/DpadRight",
            ],
            CompositeBinding::TwoKey { negative, positive } => vec![negative, positive],
            CompositeBinding::Custom {
                up,
                down,
                left,
                right,
            } => vec![up, down, left, right],
            CompositeBinding::OneModifier { modifier, binding } => vec![modifier, binding],
            CompositeBinding::TwoModifier {
                modifier1,
                modifier2,
                binding,
            } => vec![modifier1, modifier2, binding],
        },
    };
    let mut expanded = Vec::new();
    for path in paths {
        expanded.push(path);
        if let Some(axes) = super::control::stick_axes(path) {
            expanded.extend(axes);
        }
    }
    expanded
}
