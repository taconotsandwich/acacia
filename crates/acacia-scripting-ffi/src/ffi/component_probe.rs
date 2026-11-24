include!("../../../../bindings/output/managed_component_enablement.rs");

pub fn managed_component_category_exists(category: u32) -> bool {
    (0..=9).contains(&category)
}

pub fn managed_component_kind_in_category(kind: u32, category: u32) -> bool {
    match category {
        0 => matches!(kind, 0..=59 | 61..=82),
        1 => (43..=47).contains(&kind),
        2 => (3..=9).contains(&kind),
        3 => (48..=52).contains(&kind),
        4 => (21..=26).contains(&kind),
        5 => matches!(kind, 16 | 17 | 18 | 29 | 30 | 32),
        6 => matches!(kind, 32),
        7 => matches!(kind, 16 | 17 | 18 | 29 | 30),
        8 => matches!(kind, 59 | 67),
        9 => matches!(kind, 31 | 66),
        _ => false,
    }
}

/// Resolve managed component `$kind` to `$ty` when `$cfg` holds. C# gives the
/// kind an `Enabled` property from its bindgen flag, so the build fails when
/// that flag and `$ty`'s own enablement declaration disagree.
macro_rules! gated_component_exists {
    ($kind:literal, $cfg:meta, $ty:ty, $expr:expr) => {{
        #[cfg($cfg)]
        {
            const _: () = assert!(
                <$ty as acacia_ecs::Component>::ENABLEABLE
                    == $crate::ffi::component_probe::managed_component_enableable($kind),
                concat!(
                    "the bindgen enableable flag of managed component kind ",
                    stringify!($kind),
                    " disagrees with the enablement ",
                    stringify!($ty),
                    " declares"
                )
            );
            Some((acacia_core::ComponentTypeId::of::<$ty>(), $expr))
        }
        #[cfg(not($cfg))]
        {
            None
        }
    }};
}

#[path = "component_probe/animation.rs"]
mod animation;
#[path = "component_probe/audio.rs"]
mod audio;
#[path = "component_probe/core.rs"]
mod core;
#[path = "component_probe/enable.rs"]
mod enable;
#[path = "component_probe/exports.rs"]
mod exports;
pub use enable::{acacia_component_get_enabled, acacia_component_set_enabled};
#[path = "component_probe/navigation.rs"]
mod navigation;
#[path = "component_probe/packages.rs"]
mod packages;
#[path = "component_probe/particles.rs"]
mod particles;
#[path = "component_probe/physics2d.rs"]
mod physics2d;
#[path = "component_probe/physics3d.rs"]
mod physics3d;
#[path = "component_probe/render2d.rs"]
mod render2d;
#[path = "component_probe/render3d.rs"]
mod render3d;

pub use exports::{
    acacia_component_at, acacia_component_count, acacia_component_exists, acacia_component_first,
};

fn resolve_component(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    register_package_probes();
    core::exists(world, entity, kind).or_else(|| {
        PROBES
            .callbacks()
            .into_iter()
            .find_map(|probe| probe(world, entity, kind))
    })
}
pub fn managed_component_exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<bool> {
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
    (0..=82).find(|kind| {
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
        (0..=82)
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
    (0..=82)
        .filter(|kind| {
            managed_component_kind_in_category(*kind, category)
                && managed_component_exists(world, entity, *kind) == Some(true)
        })
        .nth(index as usize)
}

#[cfg(test)]
#[path = "../tests/ffi/component_probe/mod.rs"]
mod tests;

pub type ComponentProbe = fn(
    &acacia_ecs::World,
    acacia_core::Entity,
    u32,
) -> Option<(acacia_core::ComponentTypeId, bool)>;

static PROBES: crate::package_hooks::Registry<ComponentProbe> =
    crate::package_hooks::Registry::new();

pub fn register_component_probe<Owner: 'static>(probe: ComponentProbe) {
    PROBES.register::<Owner>(probe);
}

fn register_package_probes() {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        struct Animation;
        register_component_probe::<Animation>(animation::exists);
        struct Audio;
        register_component_probe::<Audio>(audio::exists);
        packages::register();
        struct Physics3d;
        register_component_probe::<Physics3d>(physics3d::exists);
        struct Render3d;
        register_component_probe::<Render3d>(render3d::exists);
        struct Particles;
        register_component_probe::<Particles>(particles::exists);
        struct Render2d;
        register_component_probe::<Render2d>(render2d::exists);
        struct Physics2d;
        register_component_probe::<Physics2d>(physics2d::exists);
        struct Navigation;
        register_component_probe::<Navigation>(navigation::exists);
    });
}
