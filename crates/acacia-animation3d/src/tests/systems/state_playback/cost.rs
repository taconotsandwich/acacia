//! What direct play costs a crowd of one-bone channels, where it weighs the most
//! against the rest of an evaluation, and what a whole crowd pays per frame.

use super::*;
use std::hint::black_box;
use std::time::{Duration, Instant};

const CROWDS: [usize; 3] = [64, 1024, 4096];
const FRAMES: usize = 60;
const RUNS: usize = 7;
/// A decision every half second at 60 updates per second.
const UPDATES_PER_DECISION: usize = 30;

fn crowd(size: usize) -> Vec<Scene> {
    (0..size).map(|_| Scene::new()).collect()
}

/// The median over [`RUNS`] of one character's update.
fn update_cost(mut crowd: Vec<Scene>, mut before: impl FnMut(&mut Scene, usize)) -> Duration {
    for scene in &mut crowd {
        scene.evaluate();
    }
    let characters = crowd.len();
    let mut runs: Vec<_> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            for frame in 0..FRAMES {
                for (index, scene) in crowd.iter_mut().enumerate() {
                    before(scene, frame + index);
                    black_box(scene.evaluate());
                }
            }
            start.elapsed() / (FRAMES * characters) as u32
        })
        .collect();
    runs.sort();
    runs[RUNS / 2]
}

/// The median over [`RUNS`] of queuing one play and its follow-on.
fn request_cost(crowd: &mut [Scene]) -> Duration {
    let characters = crowd.len();
    let mut runs: Vec<_> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            for scene in crowd.iter_mut() {
                let jump = scene.play(JUMP, 0.0);
                black_box(scene.then(jump, FALL, 0.0));
            }
            let elapsed = start.elapsed();
            for scene in crowd.iter_mut() {
                scene.evaluate();
            }
            elapsed / characters as u32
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

fn report(name: &str, characters: usize, cost: Duration) {
    println!(
        "{characters:>5} characters, {name}: {cost:?} each, {:?} a frame",
        cost * characters as u32
    );
}

#[test]
#[ignore = "explicit single-threaded CPU measurement; no GPU, assets or camera required"]
fn measure_play_channels_in_a_crowd_and_a_snapshot() {
    for characters in CROWDS {
        let idle = update_cost(crowd(characters), |_, _| {});
        report("nobody plays", characters, idle);

        let mut holding = crowd(characters);
        for scene in &mut holding {
            let jump = scene.play(JUMP, 0.0);
            scene.evaluates(6);
            assert_eq!(scene.result(jump), PlaybackResult::Completed);
        }
        report(
            "clip ended, held",
            characters,
            update_cost(holding, |_, _| {}),
        );

        let mut waiting = crowd(characters);
        for scene in &mut waiting {
            let idle = scene.play(IDLE, 0.0);
            scene.then(idle, FALL, 0.0);
        }
        report(
            "follow-on waiting",
            characters,
            update_cost(waiting, |_, _| {}),
        );

        let decisions = update_cost(crowd(characters), |scene, clock| {
            if clock % UPDATES_PER_DECISION == 0 {
                let jump = scene.play(JUMP, DT);
                scene.then(jump, FALL, DT);
            }
        });
        report("play and then every 30 updates", characters, decisions);

        let plays = update_cost(crowd(characters), |scene, _| {
            scene.play(FALL, DT);
        });
        report("a play per update", characters, plays);

        let mut requests = crowd(characters);
        report(
            "queuing a play and a then",
            characters,
            request_cost(&mut requests),
        );
    }

    let mut scene = Scene::new();
    scene.evaluate();
    println!("snapshot, no channel: {:?}", snapshot_cost(&scene));
    let jump = scene.play(JUMP, 0.5);
    scene.then(jump, FALL, 0.0);
    scene.evaluate();
    println!("snapshot, a channel:  {:?}", snapshot_cost(&scene));
}
