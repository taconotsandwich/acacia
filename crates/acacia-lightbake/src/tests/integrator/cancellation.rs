use super::*;
use crate::{BakeCancelled, BakeControl};
use std::sync::mpsc;

struct CancelDuringTrace(BakeControl);
impl TraceBackend for CancelDuringTrace {
    fn closest_hits(&self, rays: &[Ray], out: &mut [Option<Hit>]) {
        assert!(!rays.is_empty());
        out.fill(None);
        self.0.cancel();
    }
    fn occluded(&self, _rays: &[Ray], out: &mut [bool]) {
        out.fill(false);
    }
}

#[test]
fn cancellation_before_and_during_a_real_batch_returns_no_partial_probe_result() {
    let scene = BakeScene::new();
    let control = BakeControl::default();
    control.cancel();
    assert_eq!(
        bake_probes(
            &scene,
            &CpuBackend::new(&scene),
            &[Vec3::ZERO],
            &settings(4, 1),
            &control
        ),
        Err(BakeCancelled)
    );
    let control = BakeControl::default();
    let backend = CancelDuringTrace(control.clone());
    assert_eq!(
        bake_probes(
            &scene,
            &backend,
            &[Vec3::ZERO; 33],
            &settings(4, 1),
            &control
        ),
        Err(BakeCancelled)
    );
}

#[test]
fn progress_reaches_the_actual_probe_count_and_observation_preserves_every_result() {
    let mut scene = BakeScene::new();
    scene.environment = Vec3::new(1.0, 2.0, 3.0);
    let positions = [Vec3::ZERO; 33];
    let (sender, receiver) = mpsc::channel();
    let control = BakeControl::with_progress(sender).phase("Probe volumes");
    let observed = bake_probes(
        &scene,
        &CpuBackend::new(&scene),
        &positions,
        &settings(16, 0),
        &control,
    )
    .unwrap();
    assert_eq!(observed, bake(&scene, &positions, settings(16, 0)));
    let progress: Vec<_> = receiver.try_iter().collect();
    assert_eq!(progress.first().map(|value| value.completed), Some(0));
    assert_eq!(progress.iter().map(|value| value.completed).max(), Some(33));
    assert!(
        progress
            .iter()
            .all(|value| value.total == 33 && value.phase == "Probe volumes")
    );
}
