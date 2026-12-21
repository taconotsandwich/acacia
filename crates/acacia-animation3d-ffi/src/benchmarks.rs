use acacia_animation3d::{ParameterLayout, engine};
use acacia_core::AssetId;
#[cfg(test)]
use acacia_core::Entity;
use acacia_ecs::World;
#[cfg(test)]
use acacia_ffi_abi::Out;
use acacia_scripting_core::FfiPlaybackHandle;
use acacia_scripting_core::ffi::world_ptr::InstalledWorld;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};
#[cfg(test)]
use acacia_scripting_core::{FfiEntity, FfiPlaybackStatus, StatusCode};

#[cfg(test)]
use super::acacia_animator3d_query_playback;
use super::{acacia_animator3d_play_state, acacia_animator3d_then_state};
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
        out: *mut FfiPlaybackHandle,
    ) -> StatusCode {
        // SAFETY: every caller passes a writable handle or a null it expects refused.
        unsafe { acacia_animator3d_play_state(self.ffi(), CHANNEL, 1, fade, curve, restart, sync, 0, out) }
    }

    #[cfg(test)]
    pub(crate) fn play(&self) -> FfiPlaybackHandle {
        let mut out = FfiPlaybackHandle { id: 0 };
        assert_eq!(self.play_raw(0.1, Default::default(), 0, 0, &mut out), StatusCode::Ok);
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
        out: *mut FfiPlaybackHandle,
    ) -> StatusCode {
        // SAFETY: every caller passes a writable handle or a null it expects refused.
        unsafe { acacia_animator3d_then_state(self.ffi(), predecessor, CHANNEL, 2, fade, curve, early_fade, sync, out) }
    }

    #[cfg(test)]
    pub(crate) fn then(&self, predecessor: FfiPlaybackHandle) -> FfiPlaybackHandle {
        let mut out = FfiPlaybackHandle { id: 0 };
        assert_eq!(
            self.then_raw(predecessor, 0.1, Default::default(), 0.0, 0, &mut out),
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
            // SAFETY: both outputs are writable locals and the fixture owns
            // the installed world containing each target entity.
            unsafe {
                std::hint::black_box(acacia_animator3d_play_state(
                    entity,
                    CHANNEL,
                    1,
                    0.1,
                    Default::default(),
                    0,
                    0,
                    0,
                    &mut play,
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
                    &mut follow,
                ));
            }
            std::hint::black_box((play, follow));
        }
    }

    fn flush(&mut self) {
        if self.deferred {
            self.scene.flush();
        }
    }
}

#[cfg(test)]
#[path = "tests/benchmarks.rs"]
mod tests;
