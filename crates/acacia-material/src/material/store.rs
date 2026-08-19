use std::collections::HashSet;

use super::*;

/// ECS resource mapping MaterialId to type-erased materials.
pub struct MaterialStore {
    materials: HashMap<MaterialId, Box<dyn Material>>,
    reported_unhydratable: HashSet<MaterialId>,
}

impl Resource for MaterialStore {}

impl MaterialStore {
    pub fn new() -> Self {
        Self {
            materials: HashMap::new(),
            reported_unhydratable: HashSet::new(),
        }
    }

    pub fn insert<M: Material>(&mut self, id: MaterialId, material: M) {
        self.materials.insert(id, Box::new(material));
    }

    pub fn get<M: Material + 'static>(&self, id: MaterialId) -> Option<&M> {
        self.materials
            .get(&id)
            .and_then(|mat| mat.as_any().downcast_ref::<M>())
    }

    pub fn get_mut<M: Material + 'static>(&mut self, id: MaterialId) -> Option<&mut M> {
        self.materials
            .get_mut(&id)
            .and_then(|mat| mat.as_any_mut().downcast_mut::<M>())
    }

    pub fn remove(&mut self, id: MaterialId) -> bool {
        self.materials.remove(&id).is_some()
    }

    pub fn contains(&self, id: MaterialId) -> bool {
        self.materials.contains_key(&id)
    }

    pub fn pass_info(&self, id: MaterialId) -> Option<MaterialPassInfo> {
        self.materials.get(&id).map(|mat| mat.pass_info())
    }

    pub fn material(&self, id: MaterialId) -> Option<&dyn Material> {
        self.materials.get(&id).map(Box::as_ref)
    }

    pub fn iter(&self) -> impl Iterator<Item = (MaterialId, &dyn Material)> {
        self.materials
            .iter()
            .map(|(id, material)| (*id, material.as_ref()))
    }

    /// Type-erased mutable access to a stored material. Used to drive a
    /// material's base-color from a live runtime texture without knowing its
    /// concrete type (see [`Material::set_base_runtime_texture`]).
    pub fn material_mut(&mut self, id: MaterialId) -> Option<&mut dyn Material> {
        self.materials.get_mut(&id).map(Box::as_mut)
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
}

impl Default for MaterialStore {
    fn default() -> Self {
        Self::new()
    }
}
