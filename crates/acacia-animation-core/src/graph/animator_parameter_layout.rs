//! An animator's copy of its graph's parameter layout, indexed by interned name.

use core::ops::Deref;
use std::collections::HashMap;
use std::sync::Arc;

use super::parameter::ParameterLayout;
use super::parameter_name::AnimationParameterName;

/// The parameters of one kind, sorted by interned name, each with its index in the
/// layout. A graph declares few, so a binary search finds one.
type Slots = Vec<(AnimationParameterName, u16)>;

/// A [`ParameterLayout`] and, per parameter kind, where each interned name sits in it.
/// The two are built together and never change apart, so a read or a write that holds
/// an [`AnimationParameterName`] finds its slot without hashing the name. Clones share
/// one copy: an animator is cloned to show a script its deferred writes.
#[derive(Debug, Clone, Default)]
pub struct AnimatorParameterLayout(Arc<IndexedLayout>);

#[derive(Debug, Default)]
struct IndexedLayout {
    layout: ParameterLayout,
    floats: Slots,
    bools: Slots,
    ints: Slots,
    triggers: Slots,
    vec3s: Slots,
}

impl AnimatorParameterLayout {
    /// Index `layout` by the interned names of its parameters.
    pub fn new(layout: ParameterLayout) -> Self {
        Self(Arc::new(IndexedLayout {
            floats: slots(&layout.float_names),
            bools: slots(&layout.bool_names),
            ints: slots(&layout.int_names),
            triggers: slots(&layout.trigger_names),
            vec3s: slots(&layout.vec3_names),
            layout,
        }))
    }

    /// The index of the float parameter `name`.
    pub fn float_index(&self, name: AnimationParameterName) -> Option<u16> {
        index(&self.0.floats, name)
    }

    /// The index of the bool parameter `name`.
    pub fn bool_index(&self, name: AnimationParameterName) -> Option<u16> {
        index(&self.0.bools, name)
    }

    /// The index of the int parameter `name`.
    pub fn int_index(&self, name: AnimationParameterName) -> Option<u16> {
        index(&self.0.ints, name)
    }

    /// The index of the trigger parameter `name`.
    pub fn trigger_index(&self, name: AnimationParameterName) -> Option<u16> {
        index(&self.0.triggers, name)
    }

    /// The index of the Vec3 parameter `name`.
    pub fn vec3_index(&self, name: AnimationParameterName) -> Option<u16> {
        index(&self.0.vec3s, name)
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
        &self.0.layout
    }
}

impl PartialEq<ParameterLayout> for AnimatorParameterLayout {
    fn eq(&self, other: &ParameterLayout) -> bool {
        self.0.layout == *other
    }
}
