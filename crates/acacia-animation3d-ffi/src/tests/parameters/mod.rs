use acacia_animation_core::ParameterLayout;
use acacia_animation_core::engine::{
    parameter_layout_bool_names_mut, parameter_layout_float_names_mut, parameter_layout_int_names_mut,
    parameter_layout_trigger_names_mut, parameter_layout_vec3_names_mut,
};
use acacia_animation3d::components::Animator3D;
use acacia_animation3d::graph::node::AnimationGraph3D;
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::{InstalledWorld, enter_world};
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};

use super::*;
use crate::acacia_animator3d_get_speed;
use acacia_ffi_abi::Out;
use acacia_scripting_ffi::domain_commands::clear_domain_commands;

mod access;

fn world_with_animator() -> (World, FfiEntity) {
    let mut world = World::new();
    world.register_component::<Animator3D>("Animator3D");
    let entity = world.spawn();
    world.add_component(
        entity,
        engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    (world, FfiEntity::from(entity))
}

#[test]
fn parameter_name_null_with_length_reports_the_argument() {
    crate::register();
    // SAFETY: a null name with a non-zero length is rejected before any read.
    let status = unsafe { acacia_animator3d_set_float(FfiEntity(1), std::ptr::null(), 4, 1.0) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: null pointer with length 4");
}

#[test]
fn parameter_name_negative_length_reports_the_argument() {
    crate::register();
    let name = b"speed";
    // SAFETY: a negative length is rejected before the pointer is read.
    let status = unsafe { acacia_animator3d_set_float(FfiEntity(1), name.as_ptr(), -1, 1.0) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: negative length -1");
}

#[test]
fn parameter_name_null_with_zero_length_reads_as_empty() {
    crate::register();
    let (mut world, entity) = world_with_animator();
    enter_world(&mut world, |_| {
        // SAFETY: a null name with length 0 is an empty name.
        let status = unsafe { acacia_animator3d_set_float(entity, std::ptr::null(), 0, 1.0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "unknown float parameter");
    })
    .expect("no world is bound");
}

#[test]
fn parameter_getter_null_out_reports_the_argument() {
    crate::register();
    let (mut world, entity) = world_with_animator();
    let name = b"speed";
    let len = name.len() as i32;
    enter_world(&mut world, |_| {
        // SAFETY: `name` holds `len` readable bytes.
        let status = unsafe { acacia_animator3d_get_float(entity, name.as_ptr(), len, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");

        let mut speed = 0.0_f32;
        assert_eq!(
            acacia_animator3d_get_speed(entity, Out::from(&mut speed)),
            StatusCode::Ok
        );
        assert_eq!(speed, 1.0);
        assert_eq!(
            acacia_animator3d_get_speed(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}

/// A world installed for the whole test, as a host holds one between script
/// calls, with an asset server for the graph an animator waits on.
struct Scene {
    world: InstalledWorld<World>,
}

impl Scene {
    fn new() -> Self {
        let mut world = Box::new(World::new());
        world.register_component::<Animator3D>("Animator3D");
        world.insert_resource(AssetServer::new());
        let Ok(world) = InstalledWorld::install(world, |world| world) else {
            panic!("no world is bound");
        };
        Self { world }
    }

    fn host<R>(&mut self, f: impl FnOnce(&mut World) -> R) -> R {
        self.world.with_owner(f).expect("the scene's world is installed")
    }

    fn spawn_with(&mut self, animator: Animator3D) -> Entity {
        self.host(|world| {
            let entity = world.spawn();
            world.add_component(entity, animator);
            entity
        })
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        exit_deferred();
        clear_domain_commands();
    }
}

fn layout() -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    parameter_layout_float_names_mut(&mut layout).insert("speed".into(), 0);
    parameter_layout_bool_names_mut(&mut layout).insert("armed".into(), 0);
    parameter_layout_int_names_mut(&mut layout).insert("combo".into(), 0);
    parameter_layout_trigger_names_mut(&mut layout).insert("go".into(), 0);
    parameter_layout_vec3_names_mut(&mut layout).insert("aim".into(), 0);
    layout
}

fn kind_of(entity: Entity, name: &str) -> (StatusCode, u8) {
    let mut out = u8::MAX;
    // SAFETY: `name` holds `name.len()` readable bytes.
    let status = unsafe {
        acacia_animator3d_parameter_kind(entity.into(), name.as_ptr(), name.len() as i32, Out::from(&mut out))
    };
    (status, out)
}

#[test]
fn numeric_kinds_are_the_managed_contract() {
    crate::register();
    let mut scene = Scene::new();
    let entity = scene.spawn_with(engine::animator_new(AssetId::NIL, 0, &layout()));

    for deferred in [false, true] {
        if deferred {
            enter_deferred();
        }
        assert_eq!(kind_of(entity, "speed"), (StatusCode::Ok, 0));
        assert_eq!(kind_of(entity, "armed"), (StatusCode::Ok, 1));
        assert_eq!(kind_of(entity, "combo"), (StatusCode::Ok, 2));
        assert_eq!(kind_of(entity, "go"), (StatusCode::Ok, 3));
        assert_eq!(kind_of(entity, "aim"), (StatusCode::Ok, 4));
    }
}

#[test]
fn a_name_the_graph_lacks_waits_only_for_a_graph_that_can_arrive() {
    crate::register();
    let mut scene = Scene::new();
    let id = AssetId::new();
    let mut animator = engine::animator_new(id, 0, &ParameterLayout::default());
    let handle = Handle::<AnimationGraph3D>::new(id);
    engine::animator_set_graph_handle(&mut animator, handle.clone());
    let entity = scene.spawn_with(animator);
    assert_eq!(kind_of(entity, "speed").0, StatusCode::InvalidArgument);

    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert_eq!(kind_of(entity, "speed").0, StatusCode::NotReady);

    assert!(acacia_loader::engine::handle_set_missing(&handle));
    assert_eq!(kind_of(entity, "speed").0, StatusCode::InvalidArgument);
}

#[test]
fn a_bad_target_or_output_is_refused() {
    crate::register();
    let mut scene = Scene::new();
    let plain = scene.host(|world| world.spawn());
    assert_eq!(kind_of(plain, "speed").0, StatusCode::ComponentNotFound);

    let name = "speed";
    // SAFETY: `name` is valid; the null output is what is under test.
    let status =
        unsafe { acacia_animator3d_parameter_kind(plain.into(), name.as_ptr(), name.len() as i32, Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out: null pointer");

    scene.host(|world| world.despawn(plain));
    assert_eq!(kind_of(plain, "speed").0, StatusCode::EntityDead);
}

#[test]
fn no_world_is_an_internal_error() {
    crate::register();
    drop(Scene::new());
    let entity = Entity::new(1, 1);
    assert_eq!(kind_of(entity, "speed").0, StatusCode::InternalError);
}

#[test]
fn deferred_parameter_writes_validate_immediately_and_read_through_overlay() {
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_commands, end_script_overlay, flush_core_commands,
    };

    crate::register();
    let mut scene = Scene::new();
    let entity = scene.spawn_with(engine::animator_new(AssetId::NIL, 0, &layout()));
    let ffi_entity = FfiEntity::from(entity);

    begin_script_overlay();
    enter_deferred();

    let bad = b"missing";
    // SAFETY: `bad` points to `bad.len()` readable UTF-8 bytes.
    let status = unsafe { acacia_animator3d_set_float(ffi_entity, bad.as_ptr(), bad.len() as i32, 1.0) };
    assert_eq!(status, StatusCode::InvalidArgument);

    let speed = b"speed";
    // SAFETY: `speed` points to `speed.len()` readable UTF-8 bytes.
    let status = unsafe { acacia_animator3d_set_float(ffi_entity, speed.as_ptr(), speed.len() as i32, f32::NAN) };
    assert_eq!(status, StatusCode::InvalidArgument);

    // SAFETY: `speed` points to `speed.len()` readable UTF-8 bytes.
    let status = unsafe { acacia_animator3d_set_float(ffi_entity, speed.as_ptr(), speed.len() as i32, 3.25) };
    assert_eq!(status, StatusCode::Ok);

    let mut read_back = 0.0_f32;
    // SAFETY: `speed` points to `speed.len()` readable UTF-8 bytes and `read_back` is writable.
    let status = unsafe {
        acacia_animator3d_get_float(
            ffi_entity,
            speed.as_ptr(),
            speed.len() as i32,
            Out::from(&mut read_back),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(read_back, 3.25);

    exit_deferred();
    end_script_overlay();
    scene.host(flush_core_commands);

    let mut flushed = 0.0_f32;
    // SAFETY: `speed` points to `speed.len()` readable UTF-8 bytes and `flushed` is writable.
    let status =
        unsafe { acacia_animator3d_get_float(ffi_entity, speed.as_ptr(), speed.len() as i32, Out::from(&mut flushed)) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(flushed, 3.25);
    clear_commands();
}
