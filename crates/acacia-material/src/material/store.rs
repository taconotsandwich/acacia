use std::collections::HashSet;
use std::sync::Arc;

use super::*;

/// ECS resource mapping MaterialId to type-erased materials.
pub struct MaterialStore {
    materials: HashMap<MaterialId, MaterialEntry>,
    reported_unhydratable: HashSet<MaterialId>,
    revision: u64,
}

struct MaterialEntry {
    value: Box<dyn Material>,
    identity: MaterialIdentity,
}

/// Identifies the values one stored material holds: a replacement under the
/// same asset ID and an edit in place each give a new identity.
#[derive(Clone, Debug)]
pub struct MaterialIdentity(Arc<()>);
impl PartialEq for MaterialIdentity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for MaterialIdentity {}

impl Resource for MaterialStore {}

impl MaterialStore {
    pub fn new() -> Self {
        Self {
            materials: HashMap::new(),
            reported_unhydratable: HashSet::new(),
            revision: 0,
        }
    }

    /// Monotonic revision bumped on every material insert, mutable access, or
    /// removal.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn insert<M: Material>(&mut self, id: MaterialId, material: M) {
        self.revision = self.revision.wrapping_add(1);
        self.materials.insert(
            id,
            MaterialEntry {
                value: Box::new(material),
                identity: MaterialIdentity(Arc::new(())),
            },
        );
    }

    pub fn identity(&self, id: MaterialId) -> Option<MaterialIdentity> {
        self.materials.get(&id).map(|entry| entry.identity.clone())
    }

    pub fn get<M: Material + 'static>(&self, id: MaterialId) -> Option<&M> {
        self.materials
            .get(&id)
            .and_then(|mat| mat.value.as_any().downcast_ref::<M>())
    }

    pub fn get_mut<M: Material + 'static>(&mut self, id: MaterialId) -> Option<&mut M> {
        let entry = self.materials.get_mut(&id)?;
        let value = entry.value.as_any_mut().downcast_mut::<M>()?;
        entry.identity = MaterialIdentity(Arc::new(()));
        self.revision = self.revision.wrapping_add(1);
        Some(value)
    }

    pub fn remove(&mut self, id: MaterialId) -> bool {
        let removed = self.materials.remove(&id).is_some();
        if removed {
            self.revision = self.revision.wrapping_add(1);
        }
        removed
    }

    pub fn contains(&self, id: MaterialId) -> bool {
        self.materials.contains_key(&id)
    }

    pub fn pass_info(&self, id: MaterialId) -> Option<MaterialPassInfo> {
        self.materials.get(&id).map(|mat| mat.value.pass_info())
    }

    pub fn material(&self, id: MaterialId) -> Option<&dyn Material> {
        self.materials.get(&id).map(|entry| entry.value.as_ref())
    }

    pub fn iter(&self) -> impl Iterator<Item = (MaterialId, &dyn Material)> {
        self.materials
            .iter()
            .map(|(id, material)| (*id, material.value.as_ref()))
    }

    /// Records that `id` could not be hydrated and answers whether that is news.
    ///
    /// A material no loader can claim is retried on every frame forever, so the
    /// reason it cannot load has to be said once and then dropped; a message
    /// repeated sixty times a second is one nobody reads. The id is never
    /// cleared: a material that becomes loadable later still loads, it just
    /// does not re-announce the failure it recovered from.
    pub fn report_unhydratable(&mut self, id: MaterialId) -> bool {
        self.reported_unhydratable.insert(id)
    }

    /// Whether [`Self::report_unhydratable`] already recorded `id`.
    pub(crate) fn reported_unhydratable(&self, id: MaterialId) -> bool {
        self.reported_unhydratable.contains(&id)
    }
}

impl Default for MaterialStore {
    fn default() -> Self {
        Self::new()
    }
}
