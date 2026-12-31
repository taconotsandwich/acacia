//! What reading a 2D animation component, and playing a sprite clip, costs.

use acacia_animation2d::{RagdollMapping2D, SkeletonRenderer, SocketAttachment2D, SpriteAnimator};
use acacia_benchmark_support::{allocations_during, bytes_allocated_during};
use acacia_core::{AssetId, Color, Entity};
use acacia_ecs::World;
use acacia_ffi_abi::{In, Out};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

use crate::*;

const BONE: &str = "upper_arm.left";

/// An entity with a renderer, a socket and a ragdoll mapping that each hold data
/// on the heap.
fn spawn_components(world: &mut World) -> Entity {
    let entity = world.spawn();
    world.insert(entity, SkeletonRenderer::default());
    world.insert(entity, SocketAttachment2D::default());
    world.insert(entity, RagdollMapping2D::default());
    enter_world(world, |_| {
        let target = FfiEntity::from(entity);
        let tint = Color::WHITE;
        let (name, len) = (BONE.as_ptr(), BONE.len() as i32);
        let statuses = [
            acacia_skeleton_renderer_set_slot_tint_override(target, 1, In::from(&tint), 0, In::from(&tint)),
            // SAFETY: The pointer and length are those of a live string.
            unsafe { acacia_socket_attachment2d_set_bone_name(target, name, len) },
            // SAFETY: The pointer and length are those of a live string.
            unsafe { acacia_ragdoll_mapping2d_set_recovery_root_bone(target, name, len) },
        ];
        assert_eq!(statuses, [StatusCode::Ok; 3]);
    })
    .expect("no world is bound");
    entity
}

fn read_renderer(entity: FfiEntity) -> [StatusCode; 10] {
    let (mut color, mut dark) = (Color::CLEAR, Color::CLEAR);
    let (mut has, mut byte, mut order, mut len) = (0_u8, 0_u8, 0_i16, 0_u32);
    let mut texture = FfiTextureRef::from(acacia_core::TextureRef::nil());
    let mut slots = [0_u16; 4];
    [
        acacia_skeleton_renderer_get_color(entity, Out::from(&mut color)),
        acacia_skeleton_renderer_get_dark_color(entity, Out::from(&mut has), Out::from(&mut dark)),
        acacia_skeleton_renderer_get_fill(entity, Out::from(&mut color)),
        acacia_skeleton_renderer_get_sort_layer(entity, Out::from(&mut byte)),
        acacia_skeleton_renderer_get_sort_order(entity, Out::from(&mut order)),
        acacia_skeleton_renderer_get_visible(entity, Out::from(&mut byte)),
        acacia_skeleton_renderer_get_premultiplied_alpha(entity, Out::from(&mut byte)),
        acacia_skeleton_renderer_get_texture_override(entity, Out::from(&mut texture)),
        acacia_skeleton_renderer_get_slot_tint_override(
            entity,
            1,
            Out::from(&mut has),
            Out::from(&mut color),
            Out::from(&mut byte),
            Out::from(&mut dark),
        ),
        // SAFETY: The buffer and its capacity are those of a live array.
        unsafe {
            acacia_skeleton_renderer_get_separator_slots(
                entity,
                slots.as_mut_ptr(),
                slots.len() as i32,
                Out::from(&mut len),
            )
        },
    ]
}

fn read_socket_and_mapping(entity: FfiEntity) -> [StatusCode; 8] {
    let (mut byte, mut real, mut count, mut name) = (0_u8, 0.0_f32, 0_u32, [0_u8; 64]);
    let mut position = FfiVec2 { x: 0.0, y: 0.0 };
    let (buffer, capacity) = (name.as_mut_ptr(), name.len() as i32);
    [
        // SAFETY: The buffer and its capacity are those of a live array.
        unsafe { acacia_socket_attachment2d_get_bone_name(entity, buffer, capacity, Out::from(&mut count)) },
        acacia_socket_attachment2d_get_offset_position(entity, Out::from(&mut position)),
        acacia_socket_attachment2d_get_offset_rotation(entity, Out::from(&mut real)),
        acacia_ragdoll_mapping2d_get_mode(entity, Out::from(&mut byte)),
        acacia_ragdoll_mapping2d_get_blend_duration(entity, Out::from(&mut real)),
        // SAFETY: The buffer and its capacity are those of a live array.
        unsafe { acacia_ragdoll_mapping2d_get_recovery_root_bone(entity, buffer, capacity, Out::from(&mut count)) },
        acacia_ragdoll_mapping2d_get_phase(entity, Out::from(&mut byte)),
        acacia_ragdoll_mapping2d_bone_count(entity, Out::from(&mut count)),
    ]
}

fn dispatch(world: &mut World, script: impl FnOnce()) {
    enter_world(world, |_| {
        begin_script_overlay();
        enter_deferred();
        script();
        exit_deferred();
        end_script_overlay();
    })
    .expect("no world is bound");
}

#[test]
fn reading_a_component_copies_nothing() {
    crate::register();
    let mut world = World::new();
    let entity = FfiEntity::from(spawn_components(&mut world));
    let read_without_allocating = |state: &str| {
        let (statuses, allocations) = allocations_during(|| read_renderer(entity));
        assert_eq!(statuses, [StatusCode::Ok; 10], "renderer, {state}");
        assert_eq!(allocations, 0, "renderer, {state}");
        let (statuses, allocations) = allocations_during(|| read_socket_and_mapping(entity));
        assert_eq!(statuses, [StatusCode::Ok; 8], "socket and mapping, {state}");
        assert_eq!(allocations, 0, "socket and mapping, {state}");
    };
    enter_world(&mut world, |_| read_without_allocating("immediate")).expect("no world is bound");
    dispatch(&mut world, || {
        read_without_allocating("deferred");
        assert_eq!(acacia_skeleton_renderer_set_visible(entity, 0), StatusCode::Ok);
        assert_eq!(acacia_ragdoll_mapping2d_set_blend_duration(entity, 0.5), StatusCode::Ok);
        read_without_allocating("after a deferred write");
    });
    clear_commands();
}

#[test]
fn a_dispatch_copies_a_sprite_animator_for_its_first_play_only() {
    crate::register();
    let mut world = super::setup_world();
    let entity = world.spawn();
    let target = FfiEntity::from(entity);
    let clips = [AssetId::new(), AssetId::new(), AssetId::new()].map(|id| *id.value().as_bytes());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_sprite_animator_play(target, Some(&clips[0])), StatusCode::Ok);
    })
    .expect("no world is bound");
    dispatch(&mut world, || {
        let play = |clip: &[u8; 16]| {
            let (status, bytes) = bytes_allocated_during(|| acacia_sprite_animator_play(target, Some(clip)));
            assert_eq!(status, StatusCode::Ok);
            bytes
        };
        assert_eq!(acacia_sprite_animator_set_speed(target, 2.0), StatusCode::Ok);
        play(&clips[1]);
        let again = play(&clips[2]);
        assert!(
            again < size_of::<SpriteAnimator>(),
            "a second play allocated {again} bytes, an animator holds {}",
            size_of::<SpriteAnimator>()
        );
        let mut playing = 0_u8;
        assert_eq!(
            acacia_sprite_animator_is_playing(target, Out::from(&mut playing)),
            StatusCode::Ok
        );
        assert_eq!(playing, 1);
    });
    flush_core_commands(&mut world);
    let player = world.get_component::<SpriteAnimator>(entity).expect("an animator");
    let id = acacia_animation2d::engine::animator_animation(&player).id();
    assert_eq!(*id.value().as_bytes(), clips[2]);
    assert_eq!(player.speed(), 2.0);
    clear_commands();
}
