//! The animator's copy of its graph's parameter layout, indexed by interned name.

use core::ops::Deref;
use std::collections::HashMap;

use acacia_animation_core::engine::{
    parameter_layout_bool_names, parameter_layout_float_names, parameter_layout_int_names,
    parameter_layout_trigger_names, parameter_layout_vec3_names,
};
use acacia_animation_core::{AnimationParameterName, ParameterLayout};

/// The parameters of one kind, sorted by interned name, each with its index in the
/// layout. A graph declares few, so a binary search finds one.
type Slots = Vec<(AnimationParameterName, u16)>;

/// A [`ParameterLayout`] and, per parameter kind, where each interned name sits in it.
/// The two are built together and never change apart, so a read or a write that holds
/// an [`AnimationParameterName`] finds its slot without hashing the name.
#[derive(Debug, Clone, Default)]
pub(crate) struct AnimatorParameterLayout {
    layout: ParameterLayout,
    floats: Slots,
    bools: Slots,
    ints: Slots,
    triggers: Slots,
    vec3s: Slots,
}

impl AnimatorParameterLayout {
    pub(crate) fn new(layout: ParameterLayout) -> Self {
        Self {
            floats: slots(parameter_layout_float_names(&layout)),
            bools: slots(parameter_layout_bool_names(&layout)),
            ints: slots(parameter_layout_int_names(&layout)),
            triggers: slots(parameter_layout_trigger_names(&layout)),
            vec3s: slots(parameter_layout_vec3_names(&layout)),
            layout,
        }
    }

    pub(crate) fn float_index(&self, name: AnimationParameterName) -> Option<u16> {
        index(&self.floats, name)
    }

    pub(crate) fn bool_index(&self, name: AnimationParameterName) -> Option<u16> {
        index(&self.bools, name)
    }

    pub(crate) fn int_index(&self, name: AnimationParameterName) -> Option<u16> {
        index(&self.ints, name)
    }

    pub(crate) fn trigger_index(&self, name: AnimationParameterName) -> Option<u16> {
        index(&self.triggers, name)
    }

    pub(crate) fn vec3_index(&self, name: AnimationParameterName) -> Option<u16> {
        index(&self.vec3s, name)
    }
}

fn slots(names: &HashMap<String, u16>) -> Slots {
    let mut slots: Slots = names
        .iter()
        .map(|(name, &index)| (AnimationParameterName::new(name), index))
        .collect();
    slots.sort_unstable();
    slots
}

fn index(slots: &[(AnimationParameterName, u16)], name: AnimationParameterName) -> Option<u16> {
    let at = slots.binary_search_by_key(&name, |slot| slot.0).ok()?;
    Some(slots[at].1)
}

impl Deref for AnimatorParameterLayout {
    type Target = ParameterLayout;

    fn deref(&self) -> &ParameterLayout {
        &self.layout
    }
}

impl PartialEq<ParameterLayout> for AnimatorParameterLayout {
    fn eq(&self, other: &ParameterLayout) -> bool {
        self.layout == *other
    }
}
