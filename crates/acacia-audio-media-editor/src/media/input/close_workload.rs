use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::backend::LiveInput;
use super::rig::{InputCommand, spawn_input};
use acacia_benchmark_support::run_checked;

pub(super) const MIXER: &str =
    "[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses]]\nname = \"SFX\"\nid = 2\n";

pub fn run(timed: bool) -> Duration {
    run_checked(move || {
        let worker = spawn_input(|| Box::new(LiveInput), Arc::new(AtomicBool::new(false))).unwrap();
        worker.send(InputCommand::Refresh {
            mixer: MIXER.to_owned(),
        });

        acacia_benchmark_support::wait_until("input mixer never arrived", None, || {
            (worker.status().buses.iter().any(|(_, path)| path == "SFX")).then_some(())
        });
        assert_eq!(worker.status().capture, None);
        let started = timed.then(Instant::now);
        worker.close_checked();
        started.map_or(Duration::ZERO, |started| started.elapsed())
    })
}
