use super::*;
use acacia_scripting_core::{
    StatusCode,
    ffi::world_ptr::{clear_world_ptr, set_world_ptr},
};

struct Fixture {
    world: World,
    definition: *mut u8,
    payload: Vec<u8>,
    lease: *mut u8,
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
            unsafe {
                ffi::acacia_tween_definition_create(
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    &mut definition,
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
            lease: std::ptr::null_mut(),
        };
        for _ in 0..16 {
            fixture.play();
            fixture.retire();
        }
        fixture
    }
    fn play(&mut self) {
        assert!(self.lease.is_null());
        set_world_ptr(&mut self.world);
        // SAFETY: definition remains owned; payload and output are valid for the call.
        let result = unsafe {
            ffi::acacia_tween_definition_play(
                self.definition,
                self.payload.as_ptr(),
                self.payload.len() as u32,
                1,
                &mut self.lease,
            )
        };
        clear_world_ptr();
        assert_eq!(result, StatusCode::Ok);
    }
    fn retire(&mut self) {
        if self.lease.is_null() {
            return;
        }
        set_world_ptr(&mut self.world);
        // SAFETY: this fixture owns the unreleased playback lease.
        let result = unsafe { ffi::acacia_tween_lease_control(self.lease, 2, 0.) };
        clear_world_ptr();
        assert_eq!(result, StatusCode::Ok);
        TweenPlugin::drain_callbacks(&mut self.world);
        self.world
            .get_resource_mut::<CompletionQueueFfi>()
            .unwrap()
            .pending
            .clear();
        // SAFETY: consumes this fixture's sole external lease ownership.
        assert_eq!(
            unsafe { ffi::acacia_tween_lease_release(self.lease) },
            StatusCode::Ok
        );
        self.lease = std::ptr::null_mut();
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
