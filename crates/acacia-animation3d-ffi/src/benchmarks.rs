use acacia_animation_core::ParameterLayout;
use acacia_animation_core::engine::{
    parameter_layout_bool_names_mut, parameter_layout_float_names_mut, parameter_layout_int_names_mut,
    parameter_layout_trigger_names_mut, parameter_layout_vec3_names_mut,
};
use acacia_animation3d::engine;
use acacia_core::AssetId;
#[cfg(test)]
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::FfiPlaybackHandle;
use acacia_scripting_core::ffi::world_ptr::InstalledWorld;
#[cfg(test)]
use acacia_scripting_core::script_commands::flush_core_commands;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred, take_commands_for};
#[cfg(test)]
use acacia_scripting_core::{FfiEntity, FfiPlaybackStatus, StatusCode};

#[cfg(test)]
use super::acacia_animator3d_query_playback;
use super::{
    acacia_animator3d_get_float, acacia_animator3d_play_state, acacia_animator3d_set_float,
    acacia_animator3d_then_state,
};
use acacia_scripting_ffi::domain_commands::{clear_domain_commands, flush_domain_commands};

pub(crate) const CHANNEL: u32 = 10;

pub(crate) struct Scene {
    world: InstalledWorld<World>,
    #[cfg(test)]
    pub(crate) entity: Entity,
}

impl Drop for Scene {
    fn drop(&mut self) {
        exit_deferred();
        clear_domain_commands();
    }
}

pub(crate) fn scene() -> Scene {
    crate::register();
    let mut world = Box::new(World::new());
    let entity = world.spawn();
    world.insert(
        entity,
        engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    let Ok(world) = InstalledWorld::install(world, |world| world) else {
        panic!("a world is already bound on this thread");
    };
    Scene {
        world,
        #[cfg(test)]
        entity,
    }
}

impl Scene {
    #[cfg(test)]
    pub(crate) fn ffi(&self) -> FfiEntity {
        self.entity.into()
    }

    #[cfg(test)]
    pub(crate) fn play_raw(
        &self,
        fade: f32,
        curve: acacia_scripting_ffi::ffi::curve::FfiEase,
        restart: u8,
        sync: u8,
        out: Out<'_, FfiPlaybackHandle>,
    ) -> StatusCode {
        acacia_animator3d_play_state(self.ffi(), CHANNEL, 1, fade, curve, restart, sync, 0, out)
    }

    #[cfg(test)]
    pub(crate) fn play(&self) -> FfiPlaybackHandle {
        let mut out = FfiPlaybackHandle { id: 0 };
        assert_eq!(
            self.play_raw(0.1, Default::default(), 0, 0, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_ne!(out.id, 0);
        out
    }

    #[cfg(test)]
    pub(crate) fn then_raw(
        &self,
        predecessor: FfiPlaybackHandle,
        fade: f32,
        curve: acacia_scripting_ffi::ffi::curve::FfiEase,
        early_fade: f32,
        sync: u8,
        out: Out<'_, FfiPlaybackHandle>,
    ) -> StatusCode {
        acacia_animator3d_then_state(self.ffi(), predecessor, CHANNEL, 2, fade, curve, early_fade, sync, out)
    }

    #[cfg(test)]
    pub(crate) fn then(&self, predecessor: FfiPlaybackHandle) -> FfiPlaybackHandle {
        let mut out = FfiPlaybackHandle { id: 0 };
        assert_eq!(
            self.then_raw(predecessor, 0.1, Default::default(), 0.0, 0, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_ne!(out.id, 0);
        out
    }

    #[cfg(test)]
    pub(crate) fn query(&self, handle: FfiPlaybackHandle) -> (u8, u8) {
        let mut out = FfiPlaybackStatus {
            result: 255,
            contribution: 255,
        };
        let status = acacia_animator3d_query_playback(self.ffi(), handle, Out::from(&mut out));
        assert_eq!(status, StatusCode::Ok);
        (out.result, out.contribution)
    }

    /// Lend the world to host code, as the engine does between script calls.
    pub(crate) fn host<R>(&mut self, f: impl FnOnce(&mut World) -> R) -> R {
        self.world.with_owner(f).expect("the scene's world is installed")
    }

    pub(crate) fn flush(&mut self) {
        exit_deferred();
        self.host(flush_domain_commands);
    }
}

pub struct AnimationDispatchWorkload {
    scene: Scene,
    crowd: Vec<acacia_scripting_core::FfiEntity>,
    deferred: bool,
}

impl AnimationDispatchWorkload {
    pub fn new(characters: usize, deferred: bool) -> Self {
        let mut scene = scene();
        let crowd = (0..characters)
            .map(|_| {
                scene.host(|world| {
                    let entity = world.spawn();
                    world.insert(
                        entity,
                        engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default()),
                    );
                    entity.into()
                })
            })
            .collect();
        let mut workload = Self { scene, crowd, deferred };
        if deferred {
            enter_deferred();
        }
        workload.run();
        workload.flush();
        if deferred {
            enter_deferred();
        }
        workload
    }

    pub fn run(&mut self) {
        for &entity in &self.crowd {
            let mut play = FfiPlaybackHandle { id: 0 };
            let mut follow = FfiPlaybackHandle { id: 0 };
            std::hint::black_box(acacia_animator3d_play_state(
                entity,
                CHANNEL,
                1,
                0.1,
                Default::default(),
                0,
                0,
                0,
                Out::from(&mut play),
            ));
            std::hint::black_box(acacia_animator3d_then_state(
                entity,
                play,
                CHANNEL,
                2,
                0.1,
                Default::default(),
                0.0,
                0,
                Out::from(&mut follow),
            ));
            std::hint::black_box((play, follow));
        }
    }

    fn flush(&mut self) {
        if self.deferred {
            self.scene.flush();
        }
    }
}

const PARAMETER: &str = "speed";

/// The parameters of a character's graph: eight floats, four bools, two ints,
/// two triggers and an aim vector.
fn character_layout() -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    let floats = [
        PARAMETER,
        "turn",
        "lean",
        "strafe",
        "aim_pitch",
        "aim_yaw",
        "fatigue",
        "slope",
    ];
    for (index, name) in floats.into_iter().enumerate() {
        parameter_layout_float_names_mut(&mut layout).insert(name.into(), index as u16);
    }
    for (index, name) in ["grounded", "armed", "crouched", "sprinting"].into_iter().enumerate() {
        parameter_layout_bool_names_mut(&mut layout).insert(name.into(), index as u16);
    }
    for (index, name) in ["combo", "weapon"].into_iter().enumerate() {
        parameter_layout_int_names_mut(&mut layout).insert(name.into(), index as u16);
    }
    for (index, name) in ["jump", "attack"].into_iter().enumerate() {
        parameter_layout_trigger_names_mut(&mut layout).insert(name.into(), index as u16);
    }
    parameter_layout_vec3_names_mut(&mut layout).insert("aim".into(), 0);
    layout
}

/// Scripts that drive one float parameter of each character of a crowd.
pub struct AnimationParameterWorkload {
    scene: Scene,
    crowd: Vec<acacia_scripting_core::FfiEntity>,
}

impl AnimationParameterWorkload {
    /// A crowd whose scripts run inside deferred dispatch when `deferred`.
    pub fn new(characters: usize, deferred: bool) -> Self {
        let mut scene = scene();
        let layout = character_layout();
        let crowd = (0..characters)
            .map(|_| {
                scene.host(|world| {
                    let entity = world.spawn();
                    world.insert(entity, engine::animator_new(AssetId::NIL, 64, &layout));
                    entity.into()
                })
            })
            .collect();
        if deferred {
            enter_deferred();
        }
        Self { scene, crowd }
    }

    /// Each character's script sets the parameter once.
    pub fn set(&mut self) {
        for (index, &entity) in self.crowd.iter().enumerate() {
            // SAFETY: the name is readable for its length.
            let status = unsafe {
                acacia_animator3d_set_float(entity, PARAMETER.as_ptr(), PARAMETER.len() as i32, index as f32)
            };
            assert_eq!(status, acacia_scripting_core::StatusCode::Ok);
        }
    }

    /// Each character's script reads the parameter once.
    pub fn get(&mut self) {
        for &entity in &self.crowd {
            let mut value = f32::NAN;
            // SAFETY: the name is readable for its length.
            let status = unsafe {
                acacia_animator3d_get_float(
                    entity,
                    PARAMETER.as_ptr(),
                    PARAMETER.len() as i32,
                    Out::from(&mut value),
                )
            };
            assert_eq!(status, acacia_scripting_core::StatusCode::Ok);
            std::hint::black_box(value);
        }
    }

    /// Ends deferred dispatch and applies what the scripts set.
    #[cfg(test)]
    fn flush(&mut self) {
        self.scene.flush();
        assert_eq!(self.scene.host(flush_core_commands), StatusCode::Ok);
    }

    /// The parameter of the character at `index`, as the world holds it.
    #[cfg(test)]
    fn value(&mut self, index: usize) -> Option<f32> {
        let entity = acacia_core::Entity::from(self.crowd[index]);
        self.scene.host(|world| {
            let animator = world.get_component::<acacia_animation3d::Animator3D>(entity)?;
            engine::animator_get_float(&animator, PARAMETER)
        })
    }
}

impl Drop for AnimationParameterWorkload {
    /// Discards the sets no flush applied, so the next crowd starts without them.
    fn drop(&mut self) {
        self.scene.host(|world| drop(take_commands_for(world)));
    }
}

#[cfg(test)]
#[path = "tests/benchmarks.rs"]
mod tests;
