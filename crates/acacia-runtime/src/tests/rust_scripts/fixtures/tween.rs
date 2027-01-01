use acacia_core::Vector3;
use acacia_script_rs::script::{ScriptCtx, Update, script};
use acacia_tween::{Tween, TweenSettings};

/// Starts one tween of its own position through the host's `Tween` resource.
#[script(access(resource_write(Tween)))]
#[derive(Default, Clone)]
struct TweenProbe {
    started: bool,
}

impl Update for TweenProbe {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if self.started {
            return;
        }
        let entity = cx.entity();
        let mut tween = cx.resource_mut::<Tween>().expect("host tween service");
        tween
            .position(entity, Vector3::UNIT_X, 1000., TweenSettings::default())
            .expect("script starts a tween");
        self.started = true;
    }
}
