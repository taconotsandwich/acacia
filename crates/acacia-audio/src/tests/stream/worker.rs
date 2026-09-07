use super::*;
use crate::mixer::reclaim::{reclaim_channel, Reclaim};
use crate::state::AudioRuntimeControl;
use crate::DspEffect;
use std::time::Duration;

#[derive(Debug)]
struct DropNotice(Sender<std::thread::ThreadId>);

impl Drop for DropNotice {
    fn drop(&mut self) {
        self.0.send(std::thread::current().id()).unwrap();
    }
}

impl DspEffect for DropNotice {
    fn process(&mut self, _: &mut [f32], _: usize, _: usize, _: u32) {}
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, _: usize, _: f32) -> bool {
        false
    }
    fn param(&self, _: usize) -> Option<f32> {
        None
    }
    fn params(&self) -> &'static [crate::DspParam] {
        &[]
    }
    fn name(&self) -> &'static str {
        "drop notice"
    }
    fn kind(&self) -> crate::DspEffectKind {
        crate::DspEffectKind::Gain
    }
}

#[test]
fn runtime_reuses_worker_and_reclaims_between_play_generations() {
    let control = AudioRuntimeControl::new();
    let (mut reclaim_tx, reclaim_rx) = reclaim_channel(2);
    let (notice_tx, notice_rx) = crossbeam_channel::bounded(4);
    let diagnostics = AudioDiagnostics::default();
    let driver = control
        .stream_driver(2, diagnostics.clone(), reclaim_rx.clone())
        .unwrap();
    let first_generation = control.begin_generation();
    reclaim_tx
        .push(Reclaim::Effect(Box::new(DropNotice(notice_tx.clone()))))
        .unwrap();
    let worker_thread = notice_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_ne!(worker_thread, std::thread::current().id());
    let weak = Arc::downgrade(&driver);
    drop(driver);
    control.retire(first_generation);

    reclaim_tx
        .push(Reclaim::Effect(Box::new(DropNotice(notice_tx.clone()))))
        .unwrap();
    assert_eq!(
        notice_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        worker_thread
    );
    assert!(weak.upgrade().is_some());
    let second_generation = control.begin_generation();
    assert_ne!(first_generation, second_generation);
    let next = control.stream_driver(2, diagnostics, reclaim_rx).unwrap();
    assert!(Arc::ptr_eq(&weak.upgrade().unwrap(), &next));
    reclaim_tx
        .push(Reclaim::Effect(Box::new(DropNotice(notice_tx))))
        .unwrap();
    assert_eq!(
        notice_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        worker_thread
    );
    drop(next);
    drop(control);
    assert!(weak.upgrade().is_none());
}
