use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_script_rs::script::{ScriptCtx, Update, script};
use acacia_water::Water;
use glam::Vec3;

/// How many of the probe's positions had water over them, once it sampled.
pub(super) static WET: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Samples the host's water at the origin and beside it, once.
#[script(access(resource_read(Water)))]
#[derive(Default, Clone)]
struct WaterProbe {
    sampled: bool,
}

impl Update for WaterProbe {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if self.sampled {
            return;
        }
        let water = cx.resource::<Water>().expect("host water");
        let mut samples = Vec::new();
        let wet = water.sample_many_into(&[Vector3::ZERO, (Vec3::X * 20.0).to_script()], &mut samples);
        assert_eq!(samples, [water.try_sample(Vector3::ZERO), None]);
        WET.store(wet, Ordering::SeqCst);
        self.sampled = true;
    }
}
