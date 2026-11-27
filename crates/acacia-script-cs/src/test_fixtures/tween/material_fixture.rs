#[path = "material_scene.rs"]
mod scene;
use acacia_core::AssetId;
use acacia_material::{
    AuthoredMaterialOverrideStore, AuthoredMaterialPropertyKind, AuthoredMaterialStore,
    MaterialStore, PbrMaterial, material_property_key,
};
use acacia_render3d::MaterialId;
use acacia_scripting_core::ffi::access::write_world;

#[cfg_attr(
    all(windows, target_env = "msvc"),
    acacia_scripting_core::abi::native_export
)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_material_property_key(kind: u8) -> u64 {
    match kind {
        0 => material_property_key("roughness"),
        1 => material_property_key("other"),
        2 => material_property_key("tint"),
        3 => material_property_key("glow"),
        _ => 0,
    }
}

#[cfg_attr(
    all(windows, target_env = "msvc"),
    acacia_scripting_core::abi::native_export
)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_material_install() -> u64 {
    std::panic::catch_unwind(|| {
        write_world(|world| {
            let (_, id) = scene::install(world);
            world
                .get_resource::<AuthoredMaterialStore>()
                .unwrap()
                .get(id)
                .unwrap()
                .binding_signature()
        })
        .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[cfg_attr(
    all(windows, target_env = "msvc"),
    acacia_scripting_core::abi::native_export
)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_material_change(lo: u64, hi: u64, change: u8) -> u8 {
    std::panic::catch_unwind(|| {
        write_world(|world| {
            let id = MaterialId(AssetId::from_uuid(uuid::Uuid::from_u128(
                (u128::from(hi) << 64) | u128::from(lo),
            )));
            if change == 2 {
                world.insert_resource(AuthoredMaterialOverrideStore::new());
                return 1;
            }
            if change > 2 {
                return 0;
            }
            if let Some(store) = world.get_resource_mut::<MaterialStore>()
                && store.contains(id)
            {
                if change == 1 {
                    store.insert(id, PbrMaterial::default());
                } else {
                    store.remove(id);
                }
                return 1;
            }
            if let Some(store) = world.get_resource_mut::<AuthoredMaterialStore>()
                && store.contains(id)
            {
                if change == 1 {
                    store.insert(id, scene::authored());
                } else {
                    store.retain(|other| other != id);
                }
                return 1;
            }
            0
        })
        .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[cfg_attr(
    all(windows, target_env = "msvc"),
    acacia_scripting_core::abi::native_export
)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_material_override_present() -> u8 {
    std::panic::catch_unwind(|| {
        write_world(|world| {
            let id = MaterialId(AssetId::from_stable_name("test://tween-material"));
            u8::from(
                world
                    .get_resource::<AuthoredMaterialOverrideStore>()
                    .is_some_and(|store| {
                        store.get(id).is_some_and(|set| {
                            set.uniform(
                                material_property_key("roughness"),
                                AuthoredMaterialPropertyKind::Float,
                            )
                            .is_some()
                        })
                    }),
            )
        })
        .unwrap_or(0)
    })
    .unwrap_or(0)
}
