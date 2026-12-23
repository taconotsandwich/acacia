use super::blocking::MapResolution;
use super::candidates::{BindingInput, ControlValues, DeviceView};
use super::source::{BindingSourceKey, binding_value};
use super::{ActionDef, ActionMapSet, Binding};
use crate::control_path::{ActionId, ControlPathInterner};
use crate::hash::{HashMap, HashSet};
use crate::raw::RawDeviceState;
use crate::types::{ActionType, InputValue};
use crate::users::ProvidedAction;

/// The sources of each button action that were pressed while the action did
/// not read them: its map was inactive, a context above blocked the control,
/// or another scheme was in use. Each reads as released until it is let go,
/// so a button action starts only from a press it saw.
#[derive(Default)]
pub(crate) struct HeldButtons {
    sources: HashMap<ActionId, HashSet<BindingSourceKey>>,
}

/// What one user's button actions could read in a frame.
pub(crate) struct ReadableActions<'a> {
    pub maps: &'a ActionMapSet,
    pub active_scheme: Option<&'a str>,
    pub active_maps: &'a [MapResolution],
    pub provided: &'a HashMap<ActionId, ProvidedAction>,
    pub devices: &'a [DeviceView<'a>],
    pub raw_state: &'a RawDeviceState,
    pub interner: &'a ControlPathInterner,
}

impl HeldButtons {
    /// Whether the input still reads as released. A press the action never
    /// saw ends here once the input is let go.
    pub(super) fn masks(
        &mut self,
        action: ActionId,
        bindings: &[Binding],
        binding: &Binding,
        input: &BindingInput,
        value: &InputValue,
    ) -> bool {
        let Some(held) = self.sources.get_mut(&action) else {
            return false;
        };
        let index = bindings
            .iter()
            .position(|candidate| std::ptr::eq(candidate, binding))
            .expect("the binding belongs to the action");
        let source = binding_key(index, input);
        if held.contains(&source) && !is_pressed(binding, value, true) {
            held.remove(&source);
        }
        held.contains(&source)
    }

    /// Whether a provider's value for the action still reads as released.
    pub(super) fn masks_provided(&mut self, action: ActionId, value: &InputValue) -> bool {
        let Some(held) = self.sources.get_mut(&action) else {
            return false;
        };
        if !value.as_bool() {
            held.remove(&BindingSourceKey::Provider);
        }
        held.contains(&BindingSourceKey::Provider)
    }

    /// Records the sources pressed at the end of a frame that their button
    /// actions did not read in it.
    pub(crate) fn record(&mut self, frame: &ReadableActions<'_>, delta: f64) {
        let nothing = HashSet::default();
        let unblocked = ControlValues {
            raw_state: frame.raw_state,
            devices: Some(frame.devices),
            interner: frame.interner,
            blocked: &nothing,
            blocks_keyboard: false,
            block_text_edit_keys: false,
            allow_arrow_keys: false,
        };
        let mut before = std::mem::take(&mut self.sources);
        for (name, map) in &frame.maps.maps {
            let resolution = frame.active_maps.iter().find(|active| active.name == *name);
            for action in map.actions.values() {
                if action.action_type != ActionType::Button {
                    continue;
                }
                let before = before.remove(&action.action_id).unwrap_or_default();
                let readable = resolution.map(|resolution| ControlValues {
                    blocked: &resolution.blocked_controls,
                    blocks_keyboard: resolution.blocks_keyboard,
                    block_text_edit_keys: resolution.block_text_edit_keys,
                    ..unblocked
                });
                let mut held = HashSet::default();
                for (index, binding) in map.bindings.get(&action.action_id).into_iter().flatten().enumerate() {
                    let pressed = pressed_sources(frame.maps, index, binding, &unblocked, &before, delta);
                    if pressed.is_empty() {
                        continue;
                    }
                    let read = match &readable {
                        Some(readable) if frame.reads_scheme(binding) => {
                            pressed_sources(frame.maps, index, binding, readable, &before, delta)
                        }
                        _ => HashSet::default(),
                    };
                    held.extend(
                        pressed
                            .into_iter()
                            .filter(|source| before.contains(source) || !read.contains(source)),
                    );
                }
                if frame.provides(action) && (resolution.is_none() || before.contains(&BindingSourceKey::Provider)) {
                    held.insert(BindingSourceKey::Provider);
                }
                if !held.is_empty() {
                    self.sources.insert(action.action_id, held);
                }
            }
        }
    }
}

impl ReadableActions<'_> {
    fn reads_scheme(&self, binding: &Binding) -> bool {
        binding.scheme.is_empty() || binding.scheme == self.active_scheme.unwrap_or("")
    }

    fn provides(&self, action: &ActionDef) -> bool {
        self.provided
            .get(&action.action_id)
            .is_some_and(|provided| provided.value.as_bool())
    }
}

fn binding_key(index: usize, input: &BindingInput) -> BindingSourceKey {
    BindingSourceKey::Binding {
        index,
        devices: input.devices.clone(),
    }
}

fn pressed_sources(
    maps: &ActionMapSet,
    index: usize,
    binding: &Binding,
    controls: &ControlValues<'_>,
    held: &HashSet<BindingSourceKey>,
    delta: f64,
) -> HashSet<BindingSourceKey> {
    controls
        .inputs(&binding.source)
        .iter()
        .filter_map(|input| {
            let source = binding_key(index, input);
            let value = binding_value(maps, binding, input, delta);
            is_pressed(binding, &value, held.contains(&source)).then_some(source)
        })
        .collect()
}

fn is_pressed(binding: &Binding, value: &InputValue, was_pressed: bool) -> bool {
    match &binding.interaction {
        Some(interaction) => interaction.is_pressed(value, was_pressed),
        None => value.as_bool(),
    }
}
