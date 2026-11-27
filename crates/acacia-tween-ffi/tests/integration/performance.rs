use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{StatusCode, ffi::world_ptr::enter_world};
use acacia_tween::{CompletionQueueFfi, TweenClip, TweenPlugin, TweenTarget};
use acacia_tween_ffi as ffi;
use glam::Vec3;

#[path = "../../../acacia-tween/tests/support/performance.rs"]
mod metrics;
use metrics::report;

fn world() -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    TweenPlugin::initialize(&mut world, 8192).unwrap();
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::default());
    (world, entity)
}

struct Fixture {
    world: World,
    definition: *mut u8,
    payload: Vec<u8>,
    playing: Option<ffi::TweenIdFfi>,
}
impl Fixture {
    fn new(children: usize) -> Self {
        let (world, entity) = world();
        let mut clip = TweenClip::sequence();
        for index in 0..children {
            clip = clip
                .append(
                    TweenClip::to(
                        TweenTarget::<Vec3>::named(format!("n{index}")).unwrap(),
                        Vec3::ONE,
                        1.,
                        Default::default(),
                    )
                    .unwrap(),
                )
                .unwrap();
        }
        let bytes = clip.serialize().unwrap();
        let mut definition = std::ptr::null_mut();
        // SAFETY: serialized bytes and aligned output pointer remain alive.
        assert_eq!(
            // SAFETY: serialized bytes and pointer output remain alive for this call.
            unsafe {
                ffi::acacia_tween_definition_create(
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    Out::from(&mut definition),
                )
            },
            StatusCode::Ok
        );
        let mut payload = b"ATB1".to_vec();
        payload.extend((children as u32).to_le_bytes());
        payload.extend(0u32.to_le_bytes());
        for index in 0..children {
            payload.extend(((index + 1) as u32).to_le_bytes());
            payload.push(2);
            payload.push(0);
            payload.extend(
                ((u64::from(entity.generation()) << 32) | u64::from(entity.index())).to_le_bytes(),
            );
            payload.push(1);
        }
        let mut fixture = Self {
            world,
            definition,
            payload,
            playing: None,
        };
        for _ in 0..16 {
            fixture.play();
            fixture.retire();
        }
        fixture
    }
    fn play(&mut self) {
        assert!(self.playing.is_none());
        let mut id = ffi::TweenIdFfi::default();
        let result = enter_world(&mut self.world, |_scope| {
            // SAFETY: definition remains owned; payload and output are valid for the call.
            unsafe {
                ffi::acacia_tween_definition_play(
                    self.definition,
                    self.payload.as_ptr(),
                    self.payload.len() as u32,
                    Out::from(&mut id),
                )
            }
        })
        .unwrap();
        assert_eq!(result, StatusCode::Ok);
        self.playing = Some(id);
    }
    fn retire(&mut self) {
        let Some(id) = self.playing.take() else {
            return;
        };
        let result = enter_world(&mut self.world, |_scope| {
            ffi::acacia_tween_playback_control(id.session, id.index, id.generation, 2, 0.)
        })
        .unwrap();
        assert_eq!(result, StatusCode::Ok);
        TweenPlugin::drain_callbacks(&mut self.world);
        self.world
            .get_resource_mut::<CompletionQueueFfi>()
            .unwrap()
            .pending
            .clear();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.retire();
        // SAFETY: no operation still borrows the owned definition.
        unsafe {
            ffi::acacia_tween_definition_release(self.definition);
        }
    }
}

#[test]
#[ignore = "Explicit performance run; includes native binding decode and admission"]
fn native_bridge_playback_costs() {
    for children in [1, 16, 128] {
        report(
            &format!("native.bridge.warm.{children}"),
            || Fixture::new(children),
            Fixture::play,
        );
    }
}
