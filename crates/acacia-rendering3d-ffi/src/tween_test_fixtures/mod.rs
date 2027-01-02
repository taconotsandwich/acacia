//! The material tween fixtures the managed tween tests drive: renderers that
//! draw the scene materials, a key a test names by index, the changes that
//! end a material target, and the raw state of an entity's override set.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ffi_abi::guard;
use acacia_render3d::engine::{MaterialBindingLayouts, MaterialOverridesState};
use acacia_render3d::{MaterialId, MaterialOverrides, MaterialPropertyKey, MeshRenderer};
use acacia_scripting_core::ffi::access::write_world;

use crate::material_scene as scene;

fn entity_from_bits(bits: u64) -> Entity {
    Entity::new(bits as u32, (bits >> 32) as u32)
}

/// The key of the project material row `index`, or `None` past the last.
fn project_key(index: u8) -> Option<MaterialPropertyKey> {
    scene::PROJECT_PROPERTIES
        .get(usize::from(index))
        .map(|(name, _)| MaterialPropertyKey::new(name))
}

/// The hash of the project material row `index` (0 roughness, 1 tint,
/// 2 other, 3 glow), or 0 past the last.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_material_property_key(index: u8) -> u64 {
    guard(|| project_key(index).map_or(0, acacia_render3d::engine::material_property_key_bits))
}

/// Publish the scene materials and spawn a mesh renderer that draws the
/// built-in PBR material (0) or the project material (1); its entity bits,
/// or 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_material_install(material: u8) -> u64 {
    guard(|| {
        let material = match material {
            0 => scene::builtin(),
            1 => scene::project(),
            _ => return 0,
        };
        write_world(|world| {
            scene::install(world);
            let entity = scene::spawn(world, material);
            (u64::from(entity.generation()) << 32) | u64::from(entity.index())
        })
        .unwrap_or(0)
    })
}

/// End a material target on `entity`: remove its mesh renderer (0), point
/// the renderer at the other scene material (1), drop its material from
/// the binding layouts (2) or despawn it (3). 1 when the change applied.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_material_change(entity: u64, change: u8) -> u8 {
    guard(|| {
        write_world(|world| {
            let entity = entity_from_bits(entity);
            let Some(material) = world
                .get_component::<MeshRenderer>(entity)
                .map(|renderer| MaterialId::from(renderer.material()))
            else {
                return 0;
            };
            let changed = match change {
                0 => world.remove_component::<MeshRenderer>(entity),
                1 => {
                    let other = if material == scene::builtin() {
                        scene::project()
                    } else {
                        scene::builtin()
                    };
                    world
                        .get_component_mut::<MeshRenderer>(entity)
                        .is_some_and(|mut renderer| {
                            renderer.set_material(other.into());
                            true
                        })
                }
                2 => world
                    .get_resource_mut::<MaterialBindingLayouts>()
                    .is_some_and(|mut layouts| {
                        layouts.retain(|kept| kept != material);
                        true
                    }),
                3 => world.despawn(entity),
                _ => false,
            };
            u8::from(changed)
        })
        .unwrap_or(0)
    })
}

/// Whether `entity`'s override set holds an entry for the project material
/// row `index`, read from the set itself rather than through a script call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_material_override_present(entity: u64, index: u8) -> u8 {
    guard(|| {
        let Some(key) = project_key(index) else {
            return 0;
        };
        write_world(|world| {
            world
                .get_component::<MaterialOverrides>(entity_from_bits(entity))
                .map_or(0, |overrides| {
                    u8::from(MaterialOverridesState::of(&overrides).value(key).is_some())
                })
        })
        .unwrap_or(0)
    })
}
