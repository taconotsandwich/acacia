include!("../../../../bindings/output/managed_component_enablement.rs");

/// The highest managed component kind.
const LAST_KIND: u32 = 101;

pub fn managed_component_category_exists(category: u32) -> bool {
    (0..=5).contains(&category)
}

pub fn managed_component_kind_in_category(kind: u32, category: u32) -> bool {
    match category {
        0 => matches!(kind, 0..=3 | 10..=21 | 27..=43 | 48 | 53..=59 | 61..=LAST_KIND),
        1 => matches!(kind, 16 | 17 | 18 | 29 | 30 | 32 | 97),
        2 => matches!(kind, 32),
        3 => matches!(kind, 16 | 17 | 18 | 29 | 30 | 97),
        4 => matches!(kind, 59 | 67),
        5 => matches!(kind, 31 | 66),
        _ => false,
    }
}

#[doc(hidden)]
pub use acacia_core::ComponentTypeId;
#[doc(hidden)]
pub use acacia_ecs::Component;

/// Resolves managed component `$kind` to `$ty`, checking at compile time that
/// its bindgen `ENABLEABLE` flag matches `<$ty as Component>::ENABLEABLE`.
#[macro_export]
macro_rules! component_exists {
    ($kind:literal, $ty:ty, $exists:expr $(,)?) => {{
        const _: () = assert!(
            <$ty as $crate::ffi::component_probe::Component>::ENABLEABLE
                == $crate::ffi::component_probe::managed_component_enableable($kind),
            concat!(
                "the bindgen enableable flag of managed component kind ",
                stringify!($kind),
                " disagrees with the enablement ",
                stringify!($ty),
                " declares"
            )
        );
        Some(($crate::ffi::component_probe::ComponentTypeId::of::<$ty>(), $exists))
    }};
    ($kind:literal, $world:expr, $entity:expr, $ty:ty $(,)?) => {
        $crate::component_exists!($kind, $ty, $world.get_component::<$ty>($entity).is_some())
    };
}

/// Resolves managed component `$kind` to `$ty` when `$cfg` holds. C# gives the
/// kind an `Enabled` property from its bindgen flag, so the build fails when
/// that flag and `$ty`'s own enablement declaration disagree.
#[macro_export]
macro_rules! gated_component_exists {
    ($kind:literal, $cfg:meta, $ty:ty, $expr:expr $(,)?) => {{
        #[cfg($cfg)]
        {
            $crate::component_exists!($kind, $ty, $expr)
        }
        #[cfg(not($cfg))]
        {
            None
        }
    }};
    ($kind:literal, $cfg:meta, $world:expr, $entity:expr, $ty:ty $(,)?) => {
        $crate::gated_component_exists!($kind, $cfg, $ty, $world.get_component::<$ty>($entity).is_some())
    };
}

#[path = "component_probe/core.rs"]
mod core;
#[path = "component_probe/enable.rs"]
mod enable;
#[path = "component_probe/exports.rs"]
mod exports;
pub use enable::{acacia_component_get_enabled, acacia_component_set_enabled};

pub use exports::{acacia_component_at, acacia_component_count, acacia_component_exists, acacia_component_first};

fn resolve_component(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    core::exists(world, entity, kind).or_else(|| {
        PROBES
            .callbacks()
            .into_iter()
            .find_map(|probe| probe(world, entity, kind))
    })
}

/// The engine component type managed component `kind` names, whether or not
/// `entity` has one.
#[cfg(all(any(test, feature = "test-fixtures"), feature = "authoring"))]
pub(crate) fn managed_component_type(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<acacia_core::ComponentTypeId> {
    resolve_component(world, entity, kind).map(|(type_id, _)| type_id)
}

pub fn managed_component_exists(world: &acacia_ecs::World, entity: acacia_core::Entity, kind: u32) -> Option<bool> {
    resolve_component(world, entity, kind).map(|(_, exists)| exists)
}

pub fn managed_component_first(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    category: u32,
) -> Option<u32> {
    if !managed_component_category_exists(category) {
        return None;
    }
    (0..=LAST_KIND).find(|kind| {
        managed_component_kind_in_category(*kind, category)
            && managed_component_exists(world, entity, *kind) == Some(true)
    })
}

pub fn managed_component_count(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    category: u32,
) -> Option<u32> {
    if !managed_component_category_exists(category) {
        return None;
    }
    Some(
        (0..=LAST_KIND)
            .filter(|kind| {
                managed_component_kind_in_category(*kind, category)
                    && managed_component_exists(world, entity, *kind) == Some(true)
            })
            .count() as u32,
    )
}

pub fn managed_component_at(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    category: u32,
    index: u32,
) -> Option<u32> {
    if !managed_component_category_exists(category) {
        return None;
    }
    (0..=LAST_KIND)
        .filter(|kind| {
            managed_component_kind_in_category(*kind, category)
                && managed_component_exists(world, entity, *kind) == Some(true)
        })
        .nth(index as usize)
}

#[cfg(test)]
#[path = "../tests/ffi/component_probe/mod.rs"]
mod tests;

pub type ComponentProbe =
    fn(&acacia_ecs::World, acacia_core::Entity, u32) -> Option<(acacia_core::ComponentTypeId, bool)>;

static PROBES: acacia_scripting_core::hook_registry::Registry<ComponentProbe> =
    acacia_scripting_core::hook_registry::Registry::new();

pub fn register_component_probe<Owner: 'static>(probe: ComponentProbe) {
    PROBES.register::<Owner>(probe);
}
