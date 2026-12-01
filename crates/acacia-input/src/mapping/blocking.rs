use super::{ActionMapSet, BindingSource, CompositeBinding};
use crate::context::{ContextStack, InputBlocking, SystemContextRole};
use crate::hash::HashSet;
use crate::text_edit_keys::normalize_keyboard_control_path;

#[derive(Clone)]
pub(crate) struct MapResolution {
    pub name: String,
    pub blocked_controls: HashSet<String>,
    pub blocks_keyboard: bool,
    pub block_text_edit_keys: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct UiKeyboardArbitration {
    pub ui_map_active: bool,
    pub blocks_all_keyboard: bool,
    pub blocked_controls: HashSet<String>,
    pub non_rebindable_text_edit: bool,
}

pub(crate) fn context_maps(
    maps: &ActionMapSet,
    contexts: &ContextStack,
    active_scheme: Option<&str>,
) -> Vec<MapResolution> {
    let mut result = Vec::new();
    let mut blocked = HashSet::default();
    let mut blocks_keyboard_below = false;
    let text_input_claimed = contexts.any_text_input_claimed();
    let mut seen = HashSet::default();
    let scheme = active_scheme.unwrap_or("");
    for context in contexts.iter() {
        let name = &context.descriptor.map;
        if !name.starts_with("__") && seen.insert(name.clone()) {
            result.push(MapResolution {
                name: name.clone(),
                blocked_controls: blocked.clone(),
                blocks_keyboard: blocks_keyboard_below,
                block_text_edit_keys: text_input_claimed,
            });
        }
        if context.policy.blocks_keyboard || context.policy.claims_all_keys {
            blocks_keyboard_below = true;
        }
        for claimed in &context.policy.claimed_keys {
            blocked.insert(normalize_keyboard_control_path(claimed));
        }
        if context.descriptor.blocking == InputBlocking::BoundControls
            && let Some(map) = maps.maps.get(name)
        {
            for binding in map.bindings.values().flatten() {
                if binding.scheme.is_empty() || binding.scheme == scheme {
                    blocked.extend(control_paths(&binding.source).into_iter().map(str::to_owned));
                }
            }
        }
        if context.descriptor.blocking == InputBlocking::All {
            return result;
        }
    }
    let mut defaults = maps.maps.values().filter(|map| map.default).collect::<Vec<_>>();
    defaults.sort_by(|left, right| left.name.cmp(&right.name));
    for map in defaults {
        if seen.insert(map.name.clone()) {
            result.push(MapResolution {
                name: map.name.clone(),
                blocked_controls: blocked.clone(),
                blocks_keyboard: blocks_keyboard_below,
                block_text_edit_keys: text_input_claimed,
            });
        }
    }
    result
}

/// Computes what higher-priority contexts above UI block from reaching UI for `window`.
pub(crate) fn ui_keyboard_arbitration(
    maps: &ActionMapSet,
    contexts: &ContextStack,
    active_scheme: Option<&str>,
    window: u64,
) -> UiKeyboardArbitration {
    let resolved = context_maps(maps, contexts, active_scheme);
    let ui_entry = resolved.iter().find(|entry| entry.name == "UI");
    let non_rebindable_text_edit = contexts.any_text_input_claimed();
    if let Some(entry) = ui_entry {
        return UiKeyboardArbitration {
            ui_map_active: true,
            blocks_all_keyboard: entry.blocks_keyboard,
            blocked_controls: entry.blocked_controls.clone(),
            non_rebindable_text_edit,
        };
    }

    // No explicit or UI-focus context sits on the stack: any non-UI context
    // that blocks all input, blocks keyboard input, or binds controls sits
    // above unfocused UI, unless a UI context already won.
    let scheme = active_scheme.unwrap_or("");
    let mut blocked_controls = HashSet::default();
    let mut blocks_all_keyboard = false;
    for context in contexts.iter() {
        if matches!(
            context.system_role,
            Some(
                SystemContextRole::UiPointer { .. }
                    | SystemContextRole::UiFocus { .. }
                    | SystemContextRole::UiTextInput { .. }
                    | SystemContextRole::UiModal { .. }
                    | SystemContextRole::UiScreen { .. }
                    | SystemContextRole::ScriptCursor { .. }
            )
        ) {
            continue;
        }
        if context.descriptor.blocking == InputBlocking::All || context.policy.blocks_keyboard {
            blocks_all_keyboard = true;
            break;
        }
        if context.descriptor.blocking == InputBlocking::BoundControls
            && let Some(map) = maps.maps.get(&context.descriptor.map)
        {
            for binding in map.bindings.values().flatten() {
                if binding.scheme.is_empty() || binding.scheme == scheme {
                    blocked_controls.extend(control_paths(&binding.source).into_iter().map(str::to_owned));
                }
            }
        }
    }
    let _ = window;
    UiKeyboardArbitration {
        ui_map_active: false,
        blocks_all_keyboard,
        blocked_controls,
        non_rebindable_text_edit,
    }
}

pub(super) fn control_paths(source: &BindingSource) -> Vec<&str> {
    let paths: Vec<&str> = match source {
        BindingSource::Simple { path } => vec![path],
        // A usage names its control per device, so it has no path here.
        BindingSource::Usage { .. } => Vec::new(),
        BindingSource::Composite(composite) => match composite {
            CompositeBinding::TwoKey { negative, positive } => vec![negative, positive],
            CompositeBinding::Directions { up, down, left, right } => vec![up, down, left, right],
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
        if let Some(axes) = crate::raw_control::stick_axes(path) {
            expanded.extend(axes);
        }
    }
    expanded
}
