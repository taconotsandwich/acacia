//! Parameters and per-particle access.

use std::mem::MaybeUninit;

use super::*;
use acacia_app::{App, FrameExecution, Time};
use acacia_core::{AssetId, AssetRef};
use acacia_loader::{AssetServer, HandleState};
use acacia_scripting_core::FfiParticle;
#[cfg(feature = "acacia-particles3d")]
use acacia_scripting_core::FfiParticleParameterValue;
use acacia_vfx::ParticleEffect;

#[cfg(feature = "acacia-particles3d")]
fn value(kind: u8, x: f32) -> FfiParticleParameterValue {
    FfiParticleParameterValue {
        x,
        y: 0.0,
        z: 0.0,
        w: 0.0,
        int_value: 0,
        kind,
    }
}

#[cfg(feature = "acacia-particles3d")]
fn set_parameter(
    entity: FfiEntity,
    kind: u8,
    name: &str,
    data: FfiParticleParameterValue,
) -> StatusCode {
    // SAFETY: `name` is `name.len()` readable bytes.
    unsafe {
        acacia_particle_system_set_parameter(
            entity,
            kind,
            name.as_ptr(),
            name.len() as i32,
            Some(&data),
        )
    }
}

#[cfg(feature = "acacia-particles3d")]
fn reset_parameter(entity: FfiEntity, name: &str) -> FfiBool {
    let mut removed = MaybeUninit::<FfiBool>::uninit();
    // SAFETY: `name` is `name.len()` readable bytes.
    let code = unsafe {
        acacia_particle_system_reset_parameter(
            entity,
            CPU_3D,
            name.as_ptr(),
            name.len() as i32,
            Some(&mut removed),
        )
    };
    assert_eq!(code, StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote the slot.
    unsafe { removed.assume_init() }
}

fn particle(x: f32, age: f32) -> FfiParticle {
    FfiParticle {
        position: glam::Vec3::new(x, 2.0, 3.0),
        velocity: glam::Vec3::new(0.0, 1.0, 0.0),
        color: FfiColor {
            r: 1.0,
            g: 0.5,
            b: 0.25,
            a: 1.0,
        },
        age,
        lifetime: 2.0,
        size: 0.5,
        rotation: 0.1,
        angular_velocity: 0.2,
    }
}

/// A headless app with an effect capped at `max_particles` loaded.
fn effect_app(max_particles: u32) -> (App, AssetId) {
    let mut app = App::new();
    app.add_plugin(acacia_vfx::VfxPlugin);
    app.world.insert_resource(Time::new());
    #[cfg(feature = "acacia-particles3d")]
    app.world
        .register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    #[cfg(feature = "acacia-particles2d")]
    app.world
        .register_component::<acacia_ecs::GlobalTransform2D>("GlobalTransform2D");
    let mut effect = ParticleEffect::default();
    effect.lifecycle.max_particles = max_particles;
    let value = acacia_binary::to_value(&effect).expect("the effect serializes");
    let id = AssetId::new();
    let handle = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(id, &acacia_binary::binary_value::encode(&value));
    assert_eq!(handle.state(), HandleState::Loaded);
    (app, id)
}

/// Point `entity`'s CPU system at `effect` and run a frame, so the system
/// knows its effect. The node has no transform, so nothing simulates.
fn sync_effect(app: &mut App, entity: FfiEntity, kind: u8, effect: AssetId) {
    let id = acacia_core::Entity::from(entity);
    let effect = AssetRef::new(effect);
    match kind {
        #[cfg(feature = "acacia-particles3d")]
        CPU_3D => {
            app.world
                .get_component_mut::<CpuParticleSystem3D>(id)
                .expect("system")
                .effect = effect;
        }
        #[cfg(feature = "acacia-particles2d")]
        CPU_2D => {
            app.world
                .get_component_mut::<CpuParticleSystem2D>(id)
                .expect("system")
                .effect = effect;
        }
        _ => panic!("no CPU particle system of kind {kind} in this build"),
    }
    app.run_frame(FrameExecution::UpdateOnly);
}

fn read(entity: FfiEntity, kind: u8, capacity: usize) -> (Vec<FfiParticle>, i32) {
    let mut out = vec![particle(0.0, 0.0); capacity];
    let mut count = MaybeUninit::<i32>::uninit();
    let pointer = if capacity == 0 {
        std::ptr::null_mut()
    } else {
        out.as_mut_ptr()
    };
    // SAFETY: `pointer` is `capacity` writable records, or null with capacity 0.
    let code = unsafe {
        acacia_particle_system_get_particles(
            entity,
            kind,
            pointer,
            capacity as i32,
            Some(&mut count),
        )
    };
    assert_eq!(code, StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote the slot.
    (out, unsafe { count.assume_init() })
}

/// Write `particles` to the 3D CPU system and return how many it kept.
#[cfg(feature = "acacia-particles3d")]
fn write_particles(entity: FfiEntity, particles: &[FfiParticle]) -> i32 {
    let mut kept = MaybeUninit::<i32>::uninit();
    // SAFETY: `particles` is `particles.len()` readable records.
    let code = unsafe {
        acacia_particle_system_set_particles(
            entity,
            CPU_3D,
            particles.as_ptr(),
            particles.len() as i32,
            Some(&mut kept),
        )
    };
    assert_eq!(code, StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote the slot.
    unsafe { kept.assume_init() }
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn parameter_overrides_cross_by_name() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = create_system(CPU_3D);
        // No effect has loaded, so nothing is declared yet; overrides are still
        // kept for when it does.
        let mut has = MaybeUninit::new(FfiBool::TRUE);
        let name = "speed";
        // SAFETY: `name` is 5 readable bytes.
        let code = unsafe {
            acacia_particle_system_has_parameter(entity, CPU_3D, name.as_ptr(), 5, Some(&mut has))
        };
        assert_eq!(code, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert_eq!(unsafe { has.assume_init() }, FfiBool::FALSE);
        let mut out = MaybeUninit::<FfiParticleParameterValue>::uninit();
        // SAFETY: `name` is 5 readable bytes.
        let code = unsafe {
            acacia_particle_system_get_parameter(entity, CPU_3D, name.as_ptr(), 5, Some(&mut out))
        };
        assert_eq!(
            code,
            StatusCode::InvalidArgument,
            "an undeclared parameter has no value"
        );

        assert_eq!(
            set_parameter(entity, CPU_3D, name, value(0, 2.5)),
            StatusCode::Ok
        );
        with_world(|world| {
            let system = world
                .get_component::<CpuParticleSystem3D>(acacia_core::Entity::from(entity))
                .expect("system");
            let id = acacia_vfx::ParameterId::from_name(name);
            assert_eq!(
                system.parameters.get(id),
                Some(acacia_vfx::ParameterValue::Float(2.5))
            );
        });

        assert_eq!(reset_parameter(entity, name), FfiBool::TRUE);
        assert_eq!(
            reset_parameter(entity, name),
            FfiBool::FALSE,
            "nothing left to reset"
        );
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn parameter_arguments_are_checked() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = create_system(CPU_3D);
        assert_eq!(
            set_parameter(entity, CPU_3D, "p", value(6, 0.0)),
            StatusCode::InvalidArgument,
            "unknown kind"
        );
        let mut infinite = value(4, 0.0);
        infinite.z = f32::INFINITY;
        assert_eq!(
            set_parameter(entity, CPU_3D, "p", infinite),
            StatusCode::InvalidArgument
        );
        let invalid_utf8 = [0xff_u8, 0xfe];
        let data = value(0, 1.0);
        // SAFETY: `invalid_utf8` is 2 readable bytes.
        let code = unsafe {
            acacia_particle_system_set_parameter(
                entity,
                CPU_3D,
                invalid_utf8.as_ptr(),
                2,
                Some(&data),
            )
        };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "name: invalid UTF-8 at byte 0");
        // SAFETY: a null name with a length is rejected before it is read.
        let code = unsafe {
            acacia_particle_system_set_parameter(entity, CPU_3D, std::ptr::null(), 3, Some(&data))
        };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "name: null pointer with length 3");
        // SAFETY: a negative length is rejected before the name is read.
        let code = unsafe {
            acacia_particle_system_set_parameter(entity, CPU_3D, "p".as_ptr(), -1, Some(&data))
        };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "name: negative length -1");
        // SAFETY: `"p"` is 1 readable byte.
        let code =
            unsafe { acacia_particle_system_set_parameter(entity, CPU_3D, "p".as_ptr(), 1, None) };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "value: null pointer");
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn cpu_particles_can_be_written_and_read_back() {
    let (mut app, effect) = effect_app(16);
    let entity = enter_world(&mut app.world, |_| create_system(CPU_3D)).expect("no world is bound");
    sync_effect(&mut app, entity, CPU_3D, effect);
    enter_world(&mut app.world, |_| {
        let written = [particle(1.0, 0.5), particle(2.0, 0.25), particle(3.0, 0.0)];
        assert_eq!(write_particles(entity, &written), 3);
        assert_eq!(status(entity, CPU_3D).particle_count, 3);

        let (_, count) = read(entity, CPU_3D, 0);
        assert_eq!(count, 3, "a zero-capacity read only counts");
        let (two, count) = read(entity, CPU_3D, 2);
        assert_eq!(count, 3, "the count is the live count, not the copied one");
        for (read, written) in two.iter().zip(&written) {
            assert_eq!(
                (read.position, read.velocity, read.color),
                (written.position, written.velocity, written.color)
            );
            assert_eq!(
                (read.age, read.lifetime, read.size),
                (written.age, written.lifetime, written.size)
            );
        }

        // SAFETY: a null buffer with count 0 is empty and never read.
        let code = unsafe {
            acacia_particle_system_set_particles(entity, CPU_3D, std::ptr::null(), 0, None)
        };
        assert_eq!(
            code,
            StatusCode::Ok,
            "an empty write clears the particles; the written count is optional"
        );
        assert_eq!(read(entity, CPU_3D, 4).1, 0);
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn a_write_keeps_the_first_capped_particles() {
    let (mut app, effect) = effect_app(2);
    let entity = enter_world(&mut app.world, |_| create_system(CPU_3D)).expect("no world is bound");
    let written = [particle(1.0, 0.5), particle(2.0, 0.25), particle(3.0, 0.0)];
    let write = || write_particles(entity, &written);
    let before = enter_world(&mut app.world, |_| write()).expect("no world is bound");
    assert_eq!(before, 0, "nothing is kept before the effect is known");

    sync_effect(&mut app, entity, CPU_3D, effect);
    enter_world(&mut app.world, |scope| {
        assert_eq!(write(), 2, "the effect's cap");
        let (kept, count) = read(entity, CPU_3D, 3);
        assert_eq!(count, 2);
        assert_eq!((kept[0].position.x, kept[1].position.x), (1.0, 2.0));

        scope.with_mut(|world| {
            world
                .get_component_mut::<CpuParticleSystem3D>(acacia_core::Entity::from(entity))
                .expect("system")
                .max_particles = 1;
        });
        assert_eq!(write(), 1, "the system's own cap wins");
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles2d")]
fn particles_of_a_2d_system_lie_in_the_plane() {
    let (mut app, effect) = effect_app(16);
    let entity = enter_world(&mut app.world, |_| create_system(CPU_2D)).expect("no world is bound");
    sync_effect(&mut app, entity, CPU_2D, effect);
    enter_world(&mut app.world, |_| {
        let written = [particle(1.0, 0.0)];
        // SAFETY: `written` is 1 readable record.
        let code = unsafe {
            acacia_particle_system_set_particles(entity, CPU_2D, written.as_ptr(), 1, None)
        };
        assert_eq!(code, StatusCode::Ok);
        let (read_back, count) = read(entity, CPU_2D, 1);
        assert_eq!(count, 1);
        assert_eq!(read_back[0].position.x, 1.0);
        assert_eq!(read_back[0].position.z, 0.0, "a 2D system drops z");
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn gpu_particles_cannot_be_read_or_written() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = create_system(GPU_3D);
        let mut count = MaybeUninit::<i32>::uninit();
        // SAFETY: a null buffer with capacity 0 is never written.
        let code = unsafe {
            acacia_particle_system_get_particles(
                entity,
                GPU_3D,
                std::ptr::null_mut(),
                0,
                Some(&mut count),
            )
        };
        assert_eq!(code, StatusCode::InvalidArgument);
        let written = [particle(0.0, 0.0)];
        // SAFETY: `written` is 1 readable record.
        let code = unsafe {
            acacia_particle_system_set_particles(entity, GPU_3D, written.as_ptr(), 1, None)
        };
        assert_eq!(code, StatusCode::InvalidArgument);
        // SAFETY: a null buffer with a capacity is rejected before anything is written.
        let code = unsafe {
            acacia_particle_system_get_particles(
                entity,
                GPU_3D,
                std::ptr::null_mut(),
                1,
                Some(&mut count),
            )
        };
        assert_eq!(
            code,
            StatusCode::InvalidArgument,
            "a null buffer needs zero capacity"
        );
        assert_eq!(
            peek_last_error(),
            "out_particles: null pointer with length 1"
        );
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn particle_buffer_errors_name_the_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = create_system(CPU_3D);
        let mut out = [particle(0.0, 0.0); 2];
        // SAFETY: `out` is 2 writable records.
        let code = unsafe {
            acacia_particle_system_get_particles(entity, CPU_3D, out.as_mut_ptr(), 2, None)
        };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_count: null pointer");
        let mut count = MaybeUninit::<i32>::uninit();
        // SAFETY: a negative capacity is rejected before anything is written.
        let code = unsafe {
            acacia_particle_system_get_particles(
                entity,
                CPU_3D,
                out.as_mut_ptr(),
                -1,
                Some(&mut count),
            )
        };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_particles: negative length -1");
        // SAFETY: a null buffer with a count is rejected before it is read.
        let code = unsafe {
            acacia_particle_system_set_particles(entity, CPU_3D, std::ptr::null(), 1, None)
        };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "particles: null pointer with length 1");
    })
    .expect("no world is bound");
}
