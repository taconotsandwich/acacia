//! Parameters and per-particle access.

use super::*;
use acacia_scripting_core::FfiParticle;
#[cfg(feature = "acacia-particles3d")]
use acacia_scripting_core::FfiParticleParameterValue;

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
    unsafe {
        acacia_particle_system_set_parameter(entity, kind, name.as_ptr(), name.len() as i32, &data)
    }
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

fn read(entity: FfiEntity, kind: u8, capacity: usize) -> (Vec<FfiParticle>, i32) {
    let mut out = vec![particle(0.0, 0.0); capacity];
    let mut count = -1;
    let pointer = if capacity == 0 {
        std::ptr::null_mut()
    } else {
        out.as_mut_ptr()
    };
    let code = unsafe {
        acacia_particle_system_get_particles(entity, kind, pointer, capacity as i32, &mut count)
    };
    assert_eq!(code, StatusCode::Ok);
    (out, count)
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn parameter_overrides_cross_by_name() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_system(CPU_3D);
    // No effect has loaded, so nothing is declared yet; overrides are still
    // kept for when it does.
    let mut has = FfiBool::TRUE;
    let name = "speed";
    assert_eq!(
        unsafe { acacia_particle_system_has_parameter(entity, CPU_3D, name.as_ptr(), 5, &mut has) },
        StatusCode::Ok
    );
    assert_eq!(has, FfiBool::FALSE);
    let mut out = value(0, 0.0);
    assert_eq!(
        unsafe { acacia_particle_system_get_parameter(entity, CPU_3D, name.as_ptr(), 5, &mut out) },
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

    let mut removed = FfiBool::FALSE;
    let reset = |removed: &mut FfiBool| unsafe {
        acacia_particle_system_reset_parameter(entity, CPU_3D, name.as_ptr(), 5, removed)
    };
    assert_eq!(reset(&mut removed), StatusCode::Ok);
    assert_eq!(removed, FfiBool::TRUE);
    assert_eq!(reset(&mut removed), StatusCode::Ok);
    assert_eq!(removed, FfiBool::FALSE, "nothing left to reset");

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn parameter_arguments_are_checked() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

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
    assert_eq!(
        unsafe {
            acacia_particle_system_set_parameter(entity, CPU_3D, invalid_utf8.as_ptr(), 2, &data)
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_particle_system_set_parameter(entity, CPU_3D, std::ptr::null(), 3, &data) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_particle_system_set_parameter(entity, CPU_3D, "p".as_ptr(), -1, &data) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_particle_system_set_parameter(entity, CPU_3D, "p".as_ptr(), 1, std::ptr::null())
        },
        StatusCode::InvalidArgument
    );

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn cpu_particles_can_be_written_and_read_back() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_system(CPU_3D);
    let written = [particle(1.0, 0.5), particle(2.0, 0.25), particle(3.0, 0.0)];
    let mut kept = -1;
    assert_eq!(
        unsafe {
            acacia_particle_system_set_particles(entity, CPU_3D, written.as_ptr(), 3, &mut kept)
        },
        StatusCode::Ok
    );
    assert_eq!(kept, 3);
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

    assert_eq!(
        unsafe {
            acacia_particle_system_set_particles(
                entity,
                CPU_3D,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
            )
        },
        StatusCode::Ok,
        "an empty write clears the particles; the written count is optional"
    );
    assert_eq!(read(entity, CPU_3D, 4).1, 0);

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles2d")]
fn particles_of_a_2d_system_lie_in_the_plane() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_system(CPU_2D);
    let written = [particle(1.0, 0.0)];
    assert_eq!(
        unsafe {
            acacia_particle_system_set_particles(
                entity,
                CPU_2D,
                written.as_ptr(),
                1,
                std::ptr::null_mut(),
            )
        },
        StatusCode::Ok
    );
    let (read_back, count) = read(entity, CPU_2D, 1);
    assert_eq!(count, 1);
    assert_eq!(read_back[0].position.x, 1.0);
    assert_eq!(read_back[0].position.z, 0.0, "a 2D system drops z");

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn gpu_particles_cannot_be_read_or_written() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_system(GPU_3D);
    let mut count = -1;
    assert_eq!(
        unsafe {
            acacia_particle_system_get_particles(
                entity,
                GPU_3D,
                std::ptr::null_mut(),
                0,
                &mut count,
            )
        },
        StatusCode::InvalidArgument
    );
    let written = [particle(0.0, 0.0)];
    assert_eq!(
        unsafe {
            acacia_particle_system_set_particles(
                entity,
                GPU_3D,
                written.as_ptr(),
                1,
                std::ptr::null_mut(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_particle_system_get_particles(
                entity,
                GPU_3D,
                std::ptr::null_mut(),
                1,
                &mut count,
            )
        },
        StatusCode::InvalidArgument,
        "a null buffer needs zero capacity"
    );

    clear_world_ptr();
}
