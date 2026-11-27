//! Parameters and per-particle access.

use super::*;
use acacia_app::{App, FrameExecution, Time};
use acacia_core::{AssetId, AssetRef};
use acacia_loader::{AssetServer, HandleState};
use acacia_scripting_core::FfiParticle;
use acacia_scripting_core::abi::{Out, out_value};
use acacia_vfx::ParticleEffect;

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
    app.add_plugin(acacia_particles2d::ParticlePlugin2D);
    app.world.insert_resource(Time::new());
    app.world
        .register_component::<acacia_ecs::GlobalTransform2D>("GlobalTransform2D");
    let mut effect = ParticleEffect::default();
    effect.lifecycle.max_particles = max_particles;
    let value = acacia_binary::to_value(&effect).expect("the effect serializes");
    let id = AssetId::new();
    let handle = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(
            id,
            &acacia_binary::binary_value::encode(&value).unwrap(),
        );
    assert_eq!(handle.state(), HandleState::Loaded);
    (app, id)
}

/// Point `entity`'s CPU system at `effect` and run a frame, so the system
/// knows its effect. The node has no transform, so nothing simulates.
fn sync_effect(app: &mut App, entity: FfiEntity, kind: u8, effect: AssetId) {
    let id = acacia_core::Entity::from(entity);
    let effect = AssetRef::new(effect);
    match kind {
        CPU => {
            app.world
                .get_component_mut::<CpuParticleSystem2D>(id)
                .expect("system")
                .effect = effect;
        }
        _ => panic!("no CPU particle system with backend {kind}"),
    }
    app.run_frame(FrameExecution::UpdateOnly);
}

fn read(entity: FfiEntity, kind: u8, capacity: usize) -> (Vec<FfiParticle>, i32) {
    let mut out = vec![particle(0.0, 0.0); capacity];
    let pointer = if capacity == 0 {
        std::ptr::null_mut()
    } else {
        out.as_mut_ptr()
    };
    // SAFETY: `pointer` is `capacity` writable records, or null with capacity 0.
    let (code, count) = out_value(|out| unsafe {
        acacia_particle_system2d_get_particles(entity, kind, pointer, capacity as i32, out)
    });
    assert_eq!(code, StatusCode::Ok);
    (out, count)
}

#[test]
fn particles_of_a_2d_system_lie_in_the_plane() {
    let (mut app, effect) = effect_app(16);
    let entity = enter_world(&mut app.world, |_| create_system(CPU)).expect("no world is bound");
    sync_effect(&mut app, entity, CPU, effect);
    enter_world(&mut app.world, |_| {
        let written = [particle(1.0, 0.0)];
        // SAFETY: `written` is 1 readable record.
        let code = unsafe {
            acacia_particle_system2d_set_particles(entity, CPU, written.as_ptr(), 1, Out::null())
        };
        assert_eq!(code, StatusCode::Ok);
        let (read_back, count) = read(entity, CPU, 1);
        assert_eq!(count, 1);
        assert_eq!(read_back[0].position.x, 1.0);
        assert_eq!(read_back[0].position.z, 0.0, "a 2D system drops z");
    })
    .expect("no world is bound");
}
