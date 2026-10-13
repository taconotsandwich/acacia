use super::effective_audio_speed;

#[test]
fn mixer_speed_floor_matches_the_audio_timeline() {
    assert_eq!(effective_audio_speed(0.0), 0.0);
    assert_eq!(effective_audio_speed(0.005), 0.01);
    assert_eq!(effective_audio_speed(0.5), 0.5);
}
