//! FFI-surface tests for the cloth component.
//!
//! The entry points validate before they reach for the world pointer, so the
//! rejection cases run without one installed and prove exactly that: an
//! out-of-range or non-finite argument is refused ahead of any component
//! lookup. One test holds that a valid gravity write lands, two hold that the
//! getters read the component and refuse what they cannot read, and one holds the
//! domain FFI contract: the export table names every `#[unsafe(no_mangle)]`
//! item this crate declares.

use acacia_core::engine::ToGlam;
use std::path::Path;

use acacia_cloth::{Cloth, engine};
use acacia_cloth_ffi::{
    DOMAIN_FFI_EXPORTS, acacia_cloth_get_bend_stiffness, acacia_cloth_get_damping,
    acacia_cloth_get_external_acceleration, acacia_cloth_get_friction, acacia_cloth_get_gravity,
    acacia_cloth_get_self_collision_distance, acacia_cloth_get_solver_frequency, acacia_cloth_get_stretch_stiffness,
    acacia_cloth_get_use_gravity, acacia_cloth_get_world_collision_distance, acacia_cloth_set_bend_stiffness,
    acacia_cloth_set_damping, acacia_cloth_set_external_acceleration, acacia_cloth_set_friction,
    acacia_cloth_set_gravity, acacia_cloth_set_self_collision_distance, acacia_cloth_set_solver_frequency,
    acacia_cloth_set_stretch_stiffness, acacia_cloth_set_use_gravity, acacia_cloth_set_world_collision_distance,
};
use acacia_core::Vector3;
use acacia_ecs::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::ffi::access::{ffi_entity, read_world};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

#[test]
fn cloth_ffi_rejects_invalid_values_before_world_access() {
    let entity = FfiEntity(1);

    assert_eq!(
        acacia_cloth_set_stretch_stiffness(entity, f32::NAN),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_bend_stiffness(entity, -0.01),
        StatusCode::InvalidArgument
    );
    assert_eq!(acacia_cloth_set_damping(entity, 1.01), StatusCode::InvalidArgument);
    assert_eq!(
        acacia_cloth_set_external_acceleration(entity, 0.0, f32::INFINITY, 0.0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_friction(entity, f32::NEG_INFINITY),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_gravity(entity, f32::NAN, -9.81, 0.0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_self_collision_distance(entity, f32::NAN),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_world_collision_distance(entity, -0.01),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_solver_frequency(entity, 0),
        StatusCode::InvalidArgument
    );
}

/// A valid gravity write lands on the component the solver reads.
#[test]
fn cloth_gravity_write_lands_on_the_component() {
    let mut world = World::new();
    world.register_component::<Cloth>("Cloth");
    let cloth = world.spawn();
    world.add_component(cloth, Cloth::default());
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_cloth_set_gravity(ffi_entity(cloth), 0.0, -1.62, 0.5),
            StatusCode::Ok
        );
        let gravity = read_world(|world| {
            world
                .get_component::<Cloth>(cloth)
                .expect("the cloth is alive")
                .gravity()
        })
        .expect("a world pointer is installed");
        assert_eq!(gravity, Vector3::new(0.0, -1.62, 0.5));
    })
    .expect("no world is bound");
}

/// A cloth whose every solver parameter differs from the default, as one
/// authored in a node file does.
fn authored_cloth() -> Cloth {
    let mut cloth = Cloth::default();
    engine::apply_set_stretch_stiffness(&mut cloth, 0.75);
    engine::apply_set_bend_stiffness(&mut cloth, 0.5);
    engine::apply_set_damping(&mut cloth, 0.25);
    engine::apply_set_external_acceleration(&mut cloth, Vector3::new(1.0, 2.0, 3.0).to_glam());
    engine::apply_set_gravity(&mut cloth, Vector3::new(0.0, -1.62, 0.5).to_glam());
    engine::apply_set_use_gravity(&mut cloth, false);
    engine::apply_set_friction(&mut cloth, 0.125);
    engine::apply_set_self_collision_distance(&mut cloth, 0.02);
    engine::apply_set_world_collision_distance(&mut cloth, 0.04);
    engine::apply_set_solver_frequency(&mut cloth, 24);
    cloth
}

/// Every getter reports the value the component holds, not a default.
#[test]
fn cloth_getters_read_the_component() {
    let mut world = World::new();
    world.register_component::<Cloth>("Cloth");
    let cloth = world.spawn();
    world.add_component(cloth, authored_cloth());
    enter_world(&mut world, |_| {
        let entity = ffi_entity(cloth);
        assert_eq!(
            out_value(|out| acacia_cloth_get_stretch_stiffness(entity, out)),
            (StatusCode::Ok, 0.75)
        );
        assert_eq!(
            out_value(|out| acacia_cloth_get_bend_stiffness(entity, out)),
            (StatusCode::Ok, 0.5)
        );
        assert_eq!(
            out_value(|out| acacia_cloth_get_damping(entity, out)),
            (StatusCode::Ok, 0.25)
        );
        assert_eq!(
            out_value(|out| acacia_cloth_get_friction(entity, out)),
            (StatusCode::Ok, 0.125)
        );
        assert_eq!(
            out_value(|out| acacia_cloth_get_self_collision_distance(entity, out)),
            (StatusCode::Ok, 0.02)
        );
        assert_eq!(
            out_value(|out| acacia_cloth_get_world_collision_distance(entity, out)),
            (StatusCode::Ok, 0.04)
        );
        assert_eq!(
            out_value(|out| acacia_cloth_get_solver_frequency(entity, out)),
            (StatusCode::Ok, 24)
        );
        assert_eq!(
            out_value(|out| acacia_cloth_get_use_gravity(entity, out)),
            (StatusCode::Ok, 0)
        );

        let mut acceleration = [f32::NAN; 3];
        let [x, y, z] = &mut acceleration;
        assert_eq!(
            acacia_cloth_get_external_acceleration(entity, Out::from(x), Out::from(y), Out::from(z)),
            StatusCode::Ok
        );
        assert_eq!(acceleration, [1.0, 2.0, 3.0]);

        let mut gravity = [f32::NAN; 3];
        let [x, y, z] = &mut gravity;
        assert_eq!(
            acacia_cloth_get_gravity(entity, Out::from(x), Out::from(y), Out::from(z)),
            StatusCode::Ok
        );
        assert_eq!(gravity, [0.0, -1.62, 0.5]);

        assert_eq!(acacia_cloth_set_use_gravity(entity, 1), StatusCode::Ok);
        assert_eq!(
            out_value(|out| acacia_cloth_get_use_gravity(entity, out)),
            (StatusCode::Ok, 1)
        );
    })
    .expect("no world is bound");
}

/// A getter refuses a null output and an entity without a cloth, and leaves
/// the output as it was.
#[test]
fn cloth_getters_refuse_a_null_output_and_a_missing_cloth() {
    let mut world = World::new();
    world.register_component::<Cloth>("Cloth");
    let cloth = world.spawn();
    world.add_component(cloth, authored_cloth());
    let bare = world.spawn();
    enter_world(&mut world, |_| {
        let entity = ffi_entity(cloth);
        assert_eq!(
            acacia_cloth_get_damping(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        let mut gravity = [7.0_f32; 3];
        let [x, _, z] = &mut gravity;
        assert_eq!(
            acacia_cloth_get_gravity(entity, Out::from(x), Out::null(), Out::from(z)),
            StatusCode::InvalidArgument
        );
        assert_eq!(gravity, [7.0; 3]);

        let mut damping = 7.0_f32;
        assert_eq!(
            acacia_cloth_get_damping(ffi_entity(bare), Out::from(&mut damping)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(damping, 7.0);
        let mut acceleration = [7.0_f32; 3];
        let [x, y, z] = &mut acceleration;
        assert_eq!(
            acacia_cloth_get_external_acceleration(ffi_entity(bare), Out::from(x), Out::from(y), Out::from(z)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(acceleration, [7.0; 3]);
    })
    .expect("no world is bound");
}

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[unsafe(no_mangle)]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-cloth-ffi sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered cloth FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "cloth");
}
