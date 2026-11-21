use super::*;

#[test]
#[ignore = "long crowd playback correctness workload"]
fn completed_play_channels_remain_held_across_a_crowd() {
    for characters in [64, 1024, 4096] {
        let mut holding: Vec<_> = (0..characters).map(|_| Scene::new()).collect();
        for scene in &mut holding {
            let jump = scene.play(JUMP, 0.0);
            scene.evaluates(6);
            assert_eq!(scene.result(jump), PlaybackResult::Completed);
        }
    }
}
