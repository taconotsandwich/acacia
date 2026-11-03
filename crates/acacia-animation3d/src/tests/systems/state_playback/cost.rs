//! What a play channel costs a crowd of one-bone machines, where it weighs the
//! most against the rest of an evaluation.

use super::*;
use std::hint::black_box;
use std::time::{Duration, Instant};

const CHARACTERS: usize = 64;
const FRAMES: usize = 60;
const RUNS: usize = 7;

fn crowd() -> Vec<Scene> {
    (0..CHARACTERS).map(|_| Scene::new()).collect()
}

/// The median over [`RUNS`] of one character's update.
fn update_cost(mut crowd: Vec<Scene>, mut before: impl FnMut(&mut Scene)) -> Duration {
    for scene in &mut crowd {
        scene.evaluate();
    }
    let mut runs: Vec<_> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..FRAMES {
                for scene in &mut crowd {
                    before(scene);
                    black_box(scene.evaluate());
                }
            }
            start.elapsed() / (FRAMES * CHARACTERS) as u32
        })
        .collect();
    runs.sort();
    runs[RUNS / 2]
}

fn snapshot_cost(scene: &Scene) -> (usize, Duration) {
    let mut runs: Vec<_> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..FRAMES {
                black_box(scene.animator.capture_state().unwrap().to_bytes().unwrap());
            }
            start.elapsed() / FRAMES as u32
        })
        .collect();
    runs.sort();
    let bytes = scene.animator.capture_state().unwrap().to_bytes().unwrap();
    (bytes.len(), runs[RUNS / 2])
}

#[test]
#[ignore = "explicit single-threaded CPU measurement; no GPU, assets or camera required"]
fn measure_play_channels_in_a_crowd_and_a_snapshot() {
    println!("nobody plays:      {:?}", update_cost(crowd(), |_| {}));

    let mut holding = crowd();
    for scene in &mut holding {
        let jump = scene.play(JUMP, 0.0);
        scene.evaluates(6);
        assert_eq!(scene.result(jump), PlaybackResult::Completed);
    }
    println!("clip ended, held:  {:?}", update_cost(holding, |_| {}));

    let mut waiting = crowd();
    for scene in &mut waiting {
        let idle = scene.play(IDLE, 0.0);
        scene.then(idle, FALL, 0.0);
    }
    println!("follow-on waiting: {:?}", update_cost(waiting, |_| {}));

    let plays = update_cost(crowd(), |scene| {
        scene.play(FALL, DT);
    });
    println!("a play per update: {plays:?}");

    let mut scene = Scene::new();
    scene.evaluate();
    println!("snapshot, no channel: {:?}", snapshot_cost(&scene));
    let jump = scene.play(JUMP, 0.5);
    scene.then(jump, FALL, 0.0);
    scene.evaluate();
    println!("snapshot, a channel:  {:?}", snapshot_cost(&scene));
}
