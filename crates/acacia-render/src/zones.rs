use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_zone::{ZoneError, ZoneQuery, ZoneType};

/// The camera's zone query, installed before output preparers and features.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrentRenderZones {
    pub query: ZoneQuery,
    pub anchor: Option<Entity>,
}

impl Resource for CurrentRenderZones {}

impl CurrentRenderZones {
    /// Returns the active output's prepared zone query context, if installed.
    pub fn current(world: &World) -> Option<acacia_ecs::Borrow<'_, Self>> {
        world.get_resource::<Self>()
    }

    /// Resolves `binding` over `base` using this view's shared snapshot query
    /// and optional contribution eligibility predicate.
    pub fn evaluate<T>(
        &self,
        binding: &ZoneType<T>,
        base: T,
        eligibility: Option<&dyn Fn(&T) -> bool>,
    ) -> Result<T, ZoneError> {
        self.query.resolve(binding, base, eligibility)
    }
}

pub(crate) fn set_output_zones(world: &mut World, query: Option<ZoneQuery>, anchor: Option<Entity>) {
    match query {
        Some(query) => world.insert_resource(CurrentRenderZones { query, anchor }),
        None => {
            world.remove_resource::<CurrentRenderZones>();
        }
    }
}
