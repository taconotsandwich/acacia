use super::*;

#[test]
fn ducking_attacks_down_and_recovers_up_over_their_own_times() {
    let settings = AudioConcurrencyDucking {
        attack_seconds: 0.25,
        recovery_seconds: 1.0,
        ..Default::default()
    };
    let mut groups: DuckGains = [None; 8];
    let mut state = DuckingState::default();

    groups[0] = Some((7, 0.5, settings));
    state.update(groups, 0, 1_000);
    let down = state.envelope.snapshot(0, 1_000);
    assert_eq!(
        (down.initial, down.target, down.fade),
        (1.0, 0.5, AudioFade::linear(0.25))
    );

    groups[0] = Some((7, 1.0, settings));
    state.update(groups, 250, 1_000);
    let up = state.envelope.snapshot(250, 1_000);
    assert_eq!((up.initial, up.target, up.fade), (0.5, 1.0, AudioFade::linear(1.0)));
}
