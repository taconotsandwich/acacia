use super::*;
use acacia_animation3d::{BoneTransform, Skeleton3D, components::SkeletonRef};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use glam::Mat4;

#[test]
fn loaded_skeleton_distinguishes_root_from_a_missing_bone() {
    crate::register();
    let mut world = World::new();
    let entity = world.spawn();
    let skeleton = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&skeleton);
    assert!(acacia_loader::engine::handle_set_loaded(
        &skeleton,
        engine::skeleton_new(
            vec!["root".into(), "head".into()],
            vec![-1, 0],
            vec![BoneTransform::IDENTITY; 2],
            vec![Mat4::IDENTITY; 2],
        )
    ));
    world.insert(entity, SkeletonRef { skeleton });
    enter_world(&mut world, |_| {
        for (name, expected) in [("root", 0), ("head", 1), ("missing", -1)] {
            let mut index = 99;
            assert_eq!(
                // SAFETY: `name` is live UTF-8 of the given length and `index` a live local.
                unsafe {
                    acacia_skeleton3d_get_bone_index(
                        entity.into(),
                        name.as_ptr(),
                        name.len() as i32,
                        Out::from(&mut index),
                    )
                },
                StatusCode::Ok,
            );
            assert_eq!(index, expected);
        }
    })
    .expect("no world is bound");
}

#[test]
fn unavailable_skeleton_is_an_error_not_a_missing_bone() {
    crate::register();
    let mut world = World::new();
    let entity = world.spawn();
    let mut index = 99;
    let lookup = |world: &mut World, index: &mut i32| {
        // SAFETY: the name is a 4-byte literal and `index` a live local.
        enter_world(world, |_| unsafe {
            acacia_skeleton3d_get_bone_index(entity.into(), b"root".as_ptr(), 4, Out::from(index))
        })
        .expect("no world is bound")
    };
    assert_ne!(lookup(&mut world, &mut index), StatusCode::Ok);
    let skeleton = Handle::<Skeleton3D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&skeleton);
    world.insert(entity, SkeletonRef { skeleton });
    assert_eq!(lookup(&mut world, &mut index), StatusCode::InvalidArgument);
    assert_eq!(index, 99);
}
