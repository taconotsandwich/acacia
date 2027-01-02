//! Shared integration test contract for the 2D and 3D particle system FFI crates.

use acacia_app::{App, FrameExecution};
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, AssetState, Entity, Vector3};
use acacia_ecs::world::World;
use acacia_ffi_abi::{IdIn, In, Out, out_value};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{
    FfiBool, FfiColor, FfiEntity, FfiParticle, FfiParticleEmitParams, FfiParticleParameterValue, FfiParticleSystem,
    FfiParticleSystemStatus, FfiVec3, StatusCode,
};
use acacia_value::{Value, ValueShape};
use acacia_vfx::engine::component_kit::ParticleSystemComponent;
use acacia_vfx::{ParticleEffect, ParticleParameter};

pub const CPU: u8 = 1;
pub const GPU: u8 = 2;

const PLAYING: u8 = 0;
const PAUSED: u8 = 1;
const STOPPED: u8 = 2;
const FINISHING: u8 = 3;

/// Vtable of dimension-specific particle FFI exports and ECS setup hooks.
#[derive(Clone, Copy)]
pub struct ParticleSystemTestSuite {
    pub cpu_name: &'static str,
    pub gpu_name: &'static str,
    pub preserves_z: bool,
    pub install_plugin: fn(&mut App),
    pub register_transform: fn(&mut World),
    pub set_cpu_effect: fn(&mut World, Entity, AssetId),
    pub set_cpu_max_particles: fn(&mut World, Entity, u32),
    pub get: extern "C" fn(FfiEntity, u8, Out<'_, FfiParticleSystem>) -> StatusCode,
    pub set: extern "C" fn(FfiEntity, u8, In<'_, FfiParticleSystem>) -> StatusCode,
    pub get_status: extern "C" fn(FfiEntity, u8, Out<'_, FfiParticleSystemStatus>) -> StatusCode,
    pub play: extern "C" fn(FfiEntity, u8) -> StatusCode,
    pub pause: extern "C" fn(FfiEntity, u8) -> StatusCode,
    pub stop: extern "C" fn(FfiEntity, u8, u8) -> StatusCode,
    pub restart: extern "C" fn(FfiEntity, u8, FfiBool) -> StatusCode,
    pub clear: extern "C" fn(FfiEntity, u8) -> StatusCode,
    pub simulate: extern "C" fn(FfiEntity, u8, f32, FfiBool) -> StatusCode,
    pub emit: extern "C" fn(FfiEntity, u8, u32) -> StatusCode,
    pub emit_with: extern "C" fn(FfiEntity, u8, u32, In<'_, FfiParticleEmitParams>) -> StatusCode,
    pub set_parameter:
        unsafe extern "C" fn(FfiEntity, u8, *const u8, i32, In<'_, FfiParticleParameterValue>) -> StatusCode,
    pub get_parameter:
        unsafe extern "C" fn(FfiEntity, u8, *const u8, i32, Out<'_, FfiParticleParameterValue>) -> StatusCode,
    pub has_parameter: unsafe extern "C" fn(FfiEntity, u8, *const u8, i32, Out<'_, FfiBool>) -> StatusCode,
    pub reset_parameter: unsafe extern "C" fn(FfiEntity, u8, *const u8, i32, Out<'_, FfiBool>) -> StatusCode,
    pub clear_parameters: extern "C" fn(FfiEntity, u8) -> StatusCode,
    pub get_clock: unsafe extern "C" fn(FfiEntity, u8, *mut u8, i32, Out<'_, u32>) -> StatusCode,
    pub set_clock: unsafe extern "C" fn(FfiEntity, u8, *const u8, i32) -> StatusCode,
    /// The dimension's `simulate_step` export with an identity rotation.
    pub simulate_step: fn(FfiEntity, u8, IdIn<'_>, f32, FfiVec3) -> StatusCode,
    pub get_particles: unsafe extern "C" fn(FfiEntity, u8, *mut FfiParticle, i32, Out<'_, i32>) -> StatusCode,
    pub set_particles: unsafe extern "C" fn(FfiEntity, u8, *const FfiParticle, i32, Out<'_, i32>) -> StatusCode,
}

fn setup_world<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(suite: &ParticleSystemTestSuite) -> World {
    let mut world = World::new();
    world.register_component::<Cpu>(suite.cpu_name);
    world.register_component::<Gpu>(suite.gpu_name);
    world
}

fn create_system<Cpu: ParticleSystemComponent + Default, Gpu: ParticleSystemComponent + Default>(
    kind: u8,
) -> FfiEntity {
    let entity = acacia_entity_create();
    write_world(|world| {
        let id = Entity::from(entity);
        match kind {
            CPU => {
                world.add_component(id, Cpu::default());
            }
            GPU => {
                world.add_component(id, Gpu::default());
            }
            _ => panic!("no particle system with backend {kind}"),
        }
    })
    .expect("world pointer set");
    entity
}

fn authored() -> FfiParticleSystem {
    FfiParticleSystem {
        effect: [0; 16],
        seed: 0,
        max_particles: 0,
        sort_order: 0,
        sort_layer: 0,
        simulation_speed: 1.0,
        seed_mode: 0,
        auto_play: 1,
        finished_action: 0,
    }
}

fn get(suite: &ParticleSystemTestSuite, entity: FfiEntity, kind: u8) -> Result<FfiParticleSystem, StatusCode> {
    let mut out = FfiParticleSystem {
        effect: [0; 16],
        seed: 0,
        max_particles: 0,
        sort_order: 0,
        sort_layer: 0,
        simulation_speed: 0.0,
        seed_mode: 0,
        auto_play: 0,
        finished_action: 0,
    };
    match (suite.get)(entity, kind, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

fn status(suite: &ParticleSystemTestSuite, entity: FfiEntity, kind: u8) -> FfiParticleSystemStatus {
    let mut out = FfiParticleSystemStatus {
        particle_count: u32::MAX,
        pending_emit: u32::MAX,
        sub_emitter_particle_count: u32::MAX,
        playback_time: -1.0,
        state: u8::MAX,
        emitting: u8::MAX,
        alive: u8::MAX,
    };
    assert_eq!((suite.get_status)(entity, kind, Out::from(&mut out)), StatusCode::Ok);
    out
}

fn param_value(kind: u8, x: f32) -> FfiParticleParameterValue {
    FfiParticleParameterValue {
        x,
        y: 0.0,
        z: 0.0,
        w: 0.0,
        int_value: 0,
        kind,
    }
}

fn particle(x: f32, age: f32) -> FfiParticle {
    FfiParticle {
        position: Vector3::new(x, 2.0, 3.0),
        velocity: Vector3::new(0.0, 1.0, 0.0),
        color: FfiColor {
            r: 1.0,
            g: 0.5,
            b: 0.25,
            a: 1.0,
        },
        rotation: [0.5, 0.5, 0.5, 0.5],
        angular_velocity: Vector3::new(0.25, 0.5, -0.75),
        custom_data: [1.0, 2.0, 3.0, x],
        age,
        lifetime: 2.0,
        size: 0.5,
    }
}

fn effect_app(suite: &ParticleSystemTestSuite, max_particles: u32) -> (App, AssetId) {
    let mut app = App::new();
    (suite.install_plugin)(&mut app);
    app.world
        .insert_resource(acacia_app::engine::TimeState::new().into_time());
    (suite.register_transform)(&mut app.world);
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = max_particles;
    let value = acacia_binary::to_value(&effect).expect("the effect serializes");
    let id = AssetId::new();
    let encoded = acacia_binary::binary_value::encode(&value).unwrap();
    let handle = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(id, &encoded);
    assert_eq!(handle.state(), AssetState::Loaded);
    (app, id)
}

fn sync_effect(app: &mut App, suite: &ParticleSystemTestSuite, entity: FfiEntity, effect: AssetId) {
    (suite.set_cpu_effect)(&mut app.world, Entity::from(entity), effect);
    app.run_frame(FrameExecution::UpdateOnly);
}

fn get_particles(
    suite: &ParticleSystemTestSuite,
    entity: FfiEntity,
    kind: u8,
    capacity: usize,
) -> (Vec<FfiParticle>, i32) {
    let mut out = vec![particle(0.0, 0.0); capacity];
    let pointer = if capacity == 0 {
        std::ptr::null_mut()
    } else {
        out.as_mut_ptr()
    };
    // SAFETY: `pointer` is `capacity` writable records, or null with capacity 0.
    let (code, count) = out_value(|out| unsafe { (suite.get_particles)(entity, kind, pointer, capacity as i32, out) });
    assert_eq!(code, StatusCode::Ok);
    (out, count)
}

fn set_particles(suite: &ParticleSystemTestSuite, entity: FfiEntity, particles: &[FfiParticle]) -> i32 {
    // SAFETY: `particles` is `particles.len()` readable records.
    let (code, kept) =
        out_value(|out| unsafe { (suite.set_particles)(entity, CPU, particles.as_ptr(), particles.len() as i32, out) });
    assert_eq!(code, StatusCode::Ok);
    kept
}

pub fn authored_fields_round_trip<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = create_system::<Cpu, Gpu>(CPU);
        let data = FfiParticleSystem {
            effect: *AssetId::new().value().as_bytes(),
            seed: 42,
            max_particles: 512,
            sort_order: -3,
            sort_layer: 4,
            simulation_speed: 0.5,
            seed_mode: 1,
            auto_play: 0,
            finished_action: 2,
        };
        assert_eq!((suite.set)(entity, CPU, Some(&data)), StatusCode::Ok);
        assert_eq!(get(suite, entity, CPU), Ok(data));
    })
    .expect("no world is bound");
}

pub fn playback_walks_the_lifecycle<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = create_system::<Cpu, Gpu>(CPU);
        let fresh = status(suite, entity, CPU);
        assert_eq!(fresh.state, PLAYING);
        assert_eq!((fresh.emitting, fresh.particle_count), (1, 0));

        assert_eq!((suite.pause)(entity, CPU), StatusCode::Ok);
        assert_eq!(status(suite, entity, CPU).state, PAUSED);
        assert_eq!((suite.play)(entity, CPU), StatusCode::Ok);
        assert_eq!(status(suite, entity, CPU).state, PLAYING);

        assert_eq!((suite.stop)(entity, CPU, 0), StatusCode::Ok);
        let finishing = status(suite, entity, CPU);
        assert_eq!((finishing.state, finishing.emitting), (FINISHING, 0));
        assert_eq!((suite.stop)(entity, CPU, 1), StatusCode::Ok);
        assert_eq!(status(suite, entity, CPU).state, STOPPED);
        assert_eq!((suite.stop)(entity, CPU, 2), StatusCode::InvalidArgument);

        assert_eq!((suite.restart)(entity, CPU, FfiBool::TRUE), StatusCode::Ok);
        assert_eq!(status(suite, entity, CPU).state, PLAYING);

        assert_eq!((suite.simulate)(entity, CPU, 1.5, FfiBool::FALSE), StatusCode::Ok);
        for bad in [-1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                (suite.simulate)(entity, CPU, bad, FfiBool::TRUE),
                StatusCode::InvalidArgument
            );
        }
    })
    .expect("no world is bound");
}

pub fn emit_queues_particles_and_clear_drops_them<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = create_system::<Cpu, Gpu>(CPU);
        assert_eq!((suite.emit)(entity, CPU, 5), StatusCode::Ok);
        let mut params = FfiParticleEmitParams {
            position: Vector3::new(0.0, 2.0, 0.0),
            velocity: Vector3::ZERO,
            color: FfiColor {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            angular_velocity: Vector3::ZERO,
            rotation: [0.0, 0.0, 0.0, 1.0],
            custom_data: [0.5; 4],
            lifetime: 0.25,
            size: 0.0,
            flags: 1 | 4 | 64 | 128 | 256,
        };
        assert_eq!((suite.emit_with)(entity, CPU, 2, Some(&params)), StatusCode::Ok);
        assert_eq!(status(suite, entity, CPU).pending_emit, 7);

        params.flags = 512;
        assert_eq!(
            (suite.emit_with)(entity, CPU, 1, Some(&params)),
            StatusCode::InvalidArgument
        );
        assert_eq!((suite.emit_with)(entity, CPU, 1, None), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "params: null pointer");

        assert_eq!((suite.clear)(entity, CPU), StatusCode::Ok);
        let cleared = status(suite, entity, CPU);
        assert_eq!((cleared.pending_emit, cleared.state), (0, PLAYING));
    })
    .expect("no world is bound");
}

pub fn set_keeps_the_runtime_state<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = create_system::<Cpu, Gpu>(CPU);
        assert_eq!((suite.emit)(entity, CPU, 4), StatusCode::Ok);
        let data = FfiParticleSystem {
            seed: 9,
            auto_play: 0,
            ..authored()
        };
        assert_eq!((suite.set)(entity, CPU, Some(&data)), StatusCode::Ok);
        let after = status(suite, entity, CPU);
        assert_eq!((after.state, after.pending_emit), (PLAYING, 4));
    })
    .expect("no world is bound");
}

pub fn set_rejects_invalid_fields<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = create_system::<Cpu, Gpu>(CPU);
        let before = get(suite, entity, CPU).expect("system");
        let invalid = [
            FfiParticleSystem {
                seed_mode: 2,
                ..authored()
            },
            FfiParticleSystem {
                auto_play: 2,
                ..authored()
            },
            FfiParticleSystem {
                finished_action: 3,
                ..authored()
            },
            FfiParticleSystem {
                simulation_speed: -1.0,
                ..authored()
            },
            FfiParticleSystem {
                simulation_speed: f32::NAN,
                ..authored()
            },
        ];
        for data in invalid {
            assert_eq!((suite.set)(entity, CPU, Some(&data)), StatusCode::InvalidArgument);
        }
        assert_eq!(get(suite, entity, CPU), Ok(before));
    })
    .expect("no world is bound");
}

pub fn unknown_backends_are_invalid_arguments<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        for kind in [0, 3, u8::MAX] {
            assert_eq!(get(suite, entity, kind), Err(StatusCode::InvalidArgument));
            assert_eq!((suite.play)(entity, kind), StatusCode::InvalidArgument);
        }
    })
    .expect("no world is bound");
}

pub fn the_backend_picks_the_component<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = create_system::<Cpu, Gpu>(CPU);
        assert_eq!(get(suite, entity, GPU), Err(StatusCode::ComponentNotFound));

        let gpu = create_system::<Cpu, Gpu>(GPU);
        assert_eq!(get(suite, gpu, CPU), Err(StatusCode::ComponentNotFound));
        let data = FfiParticleSystem { seed: 5, ..authored() };
        assert_eq!((suite.set)(gpu, GPU, Some(&data)), StatusCode::Ok);
        assert_eq!(get(suite, gpu, GPU), Ok(data));
        assert_eq!((suite.pause)(gpu, GPU), StatusCode::Ok);
        assert_eq!(status(suite, gpu, GPU).state, PAUSED);
    })
    .expect("no world is bound");
}

pub fn bad_targets_are_reported<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let bare = acacia_entity_create();
        assert_eq!(get(suite, bare, CPU), Err(StatusCode::ComponentNotFound));
        assert_eq!((suite.get)(bare, CPU, Out::null()), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!((suite.set)(bare, CPU, None), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "data: null pointer");
        assert_eq!((suite.get_status)(bare, CPU, Out::null()), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");

        let dead = create_system::<Cpu, Gpu>(CPU);
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(dead);
        assert_eq!(get(suite, dead, CPU), Err(StatusCode::EntityDead));
        assert_eq!((suite.play)(dead, CPU), StatusCode::EntityDead);
    })
    .expect("no world is bound");
    assert_eq!(get(suite, FfiEntity(1), CPU), Err(StatusCode::InternalError));
}

pub fn set_never_inserts_a_missing_system<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(
            (suite.set)(entity, CPU, Some(&authored())),
            StatusCode::ComponentNotFound
        );
        read_world(|world| {
            assert!(world.get_component::<Cpu>(Entity::from(entity)).is_none());
        });
    })
    .expect("no world is bound");
}

pub fn deferred_scope_applies_writes_in_place_and_inserts_nothing<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};

    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |scope| {
        let system = create_system::<Cpu, Gpu>(CPU);
        let bare = acacia_entity_create();
        let data = FfiParticleSystem {
            seed: 99,
            max_particles: 32,
            ..authored()
        };

        enter_deferred();
        assert_eq!((suite.set)(system, CPU, Some(&data)), StatusCode::Ok);
        assert_eq!((suite.emit)(system, CPU, 3), StatusCode::Ok);
        assert_eq!((suite.set)(bare, CPU, Some(&data)), StatusCode::ComponentNotFound);
        assert_eq!(get(suite, system, CPU).map(|data| data.seed), Ok(99));
        assert_eq!(status(suite, system, CPU).pending_emit, 3);
        exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(
                acacia_scripting_core::script_commands::flush_core_commands(world),
                StatusCode::Ok
            );
        });
        scope.with_mut(|world| {
            assert!(world.get_component::<Cpu>(Entity::from(bare)).is_none());
        });
    })
    .expect("no world is bound");
}

pub fn parameter_overrides_cross_by_name<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = create_system::<Cpu, Gpu>(CPU);
        let mut has = FfiBool::TRUE;
        let name = "speed";
        // SAFETY: `name` is 5 readable bytes.
        let code = unsafe { (suite.has_parameter)(entity, CPU, name.as_ptr(), 5, Out::from(&mut has)) };
        assert_eq!(code, StatusCode::Ok);
        assert_eq!(has, FfiBool::FALSE);
        let mut out = param_value(u8::MAX, f32::NAN);
        // SAFETY: `name` is 5 readable bytes.
        let code = unsafe { (suite.get_parameter)(entity, CPU, name.as_ptr(), 5, Out::from(&mut out)) };
        assert_eq!(code, StatusCode::InvalidArgument);

        let val = param_value(ValueShape::Float as u8, 2.5);
        // SAFETY: `name` is 5 readable bytes.
        let code = unsafe { (suite.set_parameter)(entity, CPU, name.as_ptr(), 5, Some(&val)) };
        assert_eq!(code, StatusCode::Ok);
        read_world(|world| {
            let system = world.get_component::<Cpu>(Entity::from(entity)).expect("system");
            assert_eq!(
                system.parameter_overrides().get(ParticleParameter::from_name(name)),
                Some(Value::from_f32(2.5))
            );
        });

        let mut removed = FfiBool(u8::MAX);
        // SAFETY: `name` is 5 readable bytes.
        let code = unsafe { (suite.reset_parameter)(entity, CPU, name.as_ptr(), 5, Out::from(&mut removed)) };
        assert_eq!(code, StatusCode::Ok);
        assert_eq!(removed, FfiBool::TRUE);
        // SAFETY: `name` is 5 readable bytes.
        let code = unsafe { (suite.reset_parameter)(entity, CPU, name.as_ptr(), 5, Out::from(&mut removed)) };
        assert_eq!(code, StatusCode::Ok);
        assert_eq!(removed, FfiBool::FALSE);

        // SAFETY: `name` is 5 readable bytes.
        let code = unsafe { (suite.set_parameter)(entity, CPU, name.as_ptr(), 5, Some(&val)) };
        assert_eq!(code, StatusCode::Ok);
        assert_eq!((suite.clear_parameters)(entity, CPU), StatusCode::Ok);
        read_world(|world| {
            let system = world.get_component::<Cpu>(Entity::from(entity)).expect("system");
            assert!(system.parameter_overrides().is_empty());
        });
    })
    .expect("no world is bound");
}

fn clock_name(suite: &ParticleSystemTestSuite, entity: FfiEntity, kind: u8) -> String {
    let mut buffer = [0u8; 64];
    let mut len = u32::MAX;
    // SAFETY: `buffer` is 64 writable bytes.
    let code = unsafe { (suite.get_clock)(entity, kind, buffer.as_mut_ptr(), 64, Out::from(&mut len)) };
    assert_eq!(code, StatusCode::Ok);
    String::from_utf8(buffer[..len as usize].to_vec()).expect("UTF-8 clock name")
}

pub fn the_clock_crosses_by_name<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        for kind in [CPU, GPU] {
            let entity = create_system::<Cpu, Gpu>(kind);
            assert_eq!(clock_name(suite, entity, kind), "game");
            let name = "cutscene";
            // SAFETY: `name` is 8 readable bytes.
            let code = unsafe { (suite.set_clock)(entity, kind, name.as_ptr(), 8) };
            assert_eq!(code, StatusCode::Ok);
            assert_eq!(clock_name(suite, entity, kind), "cutscene");
            read_world(|world| {
                let id = Entity::from(entity);
                let clock = match kind {
                    CPU => world.get_component::<Cpu>(id).expect("system").clock(),
                    _ => world.get_component::<Gpu>(id).expect("system").clock(),
                };
                assert_eq!(clock.as_str(), "cutscene");
            });

            // SAFETY: `name` is 8 readable bytes; a length of 0 reads none.
            let code = unsafe { (suite.set_clock)(entity, kind, name.as_ptr(), 0) };
            assert_eq!(code, StatusCode::InvalidArgument);
            // SAFETY: a null name with length 0 reads nothing.
            let code = unsafe { (suite.set_clock)(entity, kind, std::ptr::null(), 0) };
            assert_eq!(code, StatusCode::InvalidArgument);
            let mut small = [0u8; 4];
            let mut len = 0u32;
            // SAFETY: `small` is 4 writable bytes.
            let code = unsafe { (suite.get_clock)(entity, kind, small.as_mut_ptr(), 4, Out::from(&mut len)) };
            assert_eq!(code, StatusCode::InvalidArgument);
            assert_eq!(len, 8);
            assert_eq!(clock_name(suite, entity, kind), "cutscene");
        }
    })
    .expect("no world is bound");
}

pub fn parameter_arguments_are_checked<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = create_system::<Cpu, Gpu>(CPU);
        let bad_kind = param_value(ValueShape::Quat as u8, 0.0);
        // SAFETY: `"p"` is 1 readable byte.
        let code = unsafe { (suite.set_parameter)(entity, CPU, b"p".as_ptr(), 1, Some(&bad_kind)) };
        assert_eq!(code, StatusCode::InvalidArgument);
        let mut infinite = param_value(ValueShape::Vec3 as u8, 0.0);
        infinite.z = f32::INFINITY;
        // SAFETY: `"p"` is 1 readable byte.
        let code = unsafe { (suite.set_parameter)(entity, CPU, b"p".as_ptr(), 1, Some(&infinite)) };
        assert_eq!(code, StatusCode::InvalidArgument);
        let invalid_utf8 = [0xff_u8, 0xfe];
        let data = param_value(ValueShape::Float as u8, 1.0);
        // SAFETY: `invalid_utf8` is 2 readable bytes.
        let code = unsafe { (suite.set_parameter)(entity, CPU, invalid_utf8.as_ptr(), 2, Some(&data)) };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "name: invalid UTF-8 at byte 0");
        // SAFETY: null name with length is rejected before reading.
        let code = unsafe { (suite.set_parameter)(entity, CPU, std::ptr::null(), 3, Some(&data)) };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "name: null pointer with length 3");
        // SAFETY: negative length is rejected before reading.
        let code = unsafe { (suite.set_parameter)(entity, CPU, b"p".as_ptr(), -1, Some(&data)) };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "name: negative length -1");
        // SAFETY: `"p"` is 1 readable byte.
        let code = unsafe { (suite.set_parameter)(entity, CPU, b"p".as_ptr(), 1, None) };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "value: null pointer");
    })
    .expect("no world is bound");
}

pub fn cpu_particles_can_be_written_and_read_back<Cpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
{
    let (mut app, effect) = effect_app(suite, 16);
    let entity = enter_world(&mut app.world, |_| create_system::<Cpu, Cpu>(CPU)).expect("no world is bound");
    sync_effect(&mut app, suite, entity, effect);
    enter_world(&mut app.world, |_| {
        let written = [particle(1.0, 0.5), particle(2.0, 0.25), particle(3.0, 0.0)];
        assert_eq!(set_particles(suite, entity, &written), 3);
        assert_eq!(status(suite, entity, CPU).particle_count, 3);

        let (_, count) = get_particles(suite, entity, CPU, 0);
        assert_eq!(count, 3);
        let (two, count) = get_particles(suite, entity, CPU, 2);
        assert_eq!(count, 3);
        for (read, written) in two.iter().zip(&written) {
            let expected_pos = if suite.preserves_z {
                written.position
            } else {
                written.position.to_glam().truncate().extend(0.0).to_script()
            };
            assert_eq!(
                (read.position, read.velocity, read.color),
                (expected_pos, written.velocity, written.color)
            );
            assert_eq!(
                (read.age, read.lifetime, read.size),
                (written.age, written.lifetime, written.size)
            );
            // A 2D particle keeps one angle and one rate, in the first lane.
            let (rotation, angular_velocity) = if suite.preserves_z {
                (written.rotation, written.angular_velocity)
            } else {
                (
                    [written.rotation[0], 0.0, 0.0, 0.0],
                    Vector3::new(written.angular_velocity.x, 0.0, 0.0),
                )
            };
            assert_eq!(
                (read.rotation, read.angular_velocity, read.custom_data),
                (rotation, angular_velocity, written.custom_data)
            );
        }

        // SAFETY: null buffer with count 0 is empty and never read.
        let code = unsafe { (suite.set_particles)(entity, CPU, std::ptr::null(), 0, Out::null()) };
        assert_eq!(code, StatusCode::Ok);
        assert_eq!(get_particles(suite, entity, CPU, 4).1, 0);
    })
    .expect("no world is bound");
}

pub fn simulate_step_runs_a_loaded_effect<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let (mut app, effect) = effect_app(suite, 16);
    app.world.register_component::<Gpu>(suite.gpu_name);
    enter_world(&mut app.world, |_| {
        let origin = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
        let id = *acacia_core::engine::asset_id_as_bytes(&effect);
        for kind in [CPU, GPU] {
            let entity = create_system::<Cpu, Gpu>(kind);
            assert_eq!(
                (suite.simulate_step)(entity, kind, Some(&id), 0.25, origin),
                StatusCode::Ok
            );
            let after = status(suite, entity, kind);
            assert_eq!(after.sub_emitter_particle_count, 0);
            if kind == CPU {
                assert_eq!(after.playback_time, 0.25);
            }
        }

        let entity = create_system::<Cpu, Gpu>(CPU);
        let unknown = *acacia_core::engine::asset_id_as_bytes(&AssetId::new());
        assert_eq!(
            (suite.simulate_step)(entity, CPU, Some(&unknown), 0.25, origin),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            (suite.simulate_step)(entity, CPU, None, 0.25, origin),
            StatusCode::InvalidArgument
        );
        assert!(peek_last_error().contains("effect"));
        for dt in [-1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                (suite.simulate_step)(entity, CPU, Some(&id), dt, origin),
                StatusCode::InvalidArgument
            );
        }
        let far = FfiVec3 {
            x: f32::NAN,
            y: 0.0,
            z: 0.0,
        };
        assert_eq!(
            (suite.simulate_step)(entity, CPU, Some(&id), 0.25, far),
            StatusCode::InvalidArgument
        );
        assert_eq!(status(suite, entity, CPU).playback_time, 0.0);
        assert_eq!(
            (suite.simulate_step)(entity, 9, Some(&id), 0.25, origin),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

pub fn a_write_keeps_the_first_capped_particles<Cpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
{
    let (mut app, effect) = effect_app(suite, 2);
    let entity = enter_world(&mut app.world, |_| create_system::<Cpu, Cpu>(CPU)).expect("no world is bound");
    let written = [particle(1.0, 0.5), particle(2.0, 0.25), particle(3.0, 0.0)];
    let before = enter_world(&mut app.world, |_| set_particles(suite, entity, &written)).expect("no world is bound");
    assert_eq!(before, 0);

    sync_effect(&mut app, suite, entity, effect);
    enter_world(&mut app.world, |scope| {
        assert_eq!(set_particles(suite, entity, &written), 2);
        let (kept, count) = get_particles(suite, entity, CPU, 3);
        assert_eq!(count, 2);
        assert_eq!((kept[0].position.x, kept[1].position.x), (1.0, 2.0));

        scope.with_mut(|world| (suite.set_cpu_max_particles)(world, Entity::from(entity), 1));
        assert_eq!(set_particles(suite, entity, &written), 1);
    })
    .expect("no world is bound");
}

pub fn gpu_particles_cannot_be_read_or_written<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = create_system::<Cpu, Gpu>(GPU);
        // SAFETY: null buffer with capacity 0 is never written.
        let (code, _) = out_value(|out| unsafe { (suite.get_particles)(entity, GPU, std::ptr::null_mut(), 0, out) });
        assert_eq!(code, StatusCode::InvalidArgument);
        let written = [particle(0.0, 0.0)];
        // SAFETY: `written` is 1 readable record.
        let code = unsafe { (suite.set_particles)(entity, GPU, written.as_ptr(), 1, Out::null()) };
        assert_eq!(code, StatusCode::InvalidArgument);
        // SAFETY: null buffer with capacity 1 is rejected before writing.
        let (code, _) = out_value(|out| unsafe { (suite.get_particles)(entity, GPU, std::ptr::null_mut(), 1, out) });
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_particles: null pointer with length 1");
    })
    .expect("no world is bound");
}

pub fn particle_buffer_errors_name_the_argument<Cpu, Gpu>(suite: &ParticleSystemTestSuite)
where
    Cpu: ParticleSystemComponent + Default,
    Gpu: ParticleSystemComponent + Default,
{
    let mut world = setup_world::<Cpu, Gpu>(suite);
    enter_world(&mut world, |_| {
        let entity = create_system::<Cpu, Gpu>(CPU);
        let mut out = [particle(0.0, 0.0); 2];
        // SAFETY: `out` is 2 writable records.
        let code = unsafe { (suite.get_particles)(entity, CPU, out.as_mut_ptr(), 2, Out::null()) };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_count: null pointer");
        // SAFETY: negative capacity is rejected before writing.
        let (code, _) = out_value(|count| unsafe { (suite.get_particles)(entity, CPU, out.as_mut_ptr(), -1, count) });
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_particles: negative length -1");
        // SAFETY: null buffer with count 1 is rejected before reading.
        let code = unsafe { (suite.set_particles)(entity, CPU, std::ptr::null(), 1, Out::null()) };
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "particles: null pointer with length 1");
    })
    .expect("no world is bound");
}
