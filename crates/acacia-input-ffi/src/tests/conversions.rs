use super::*;

#[test]
fn action_phase_round_trip() {
    for phase in [
        acacia_input::ActionPhase::Waiting,
        acacia_input::ActionPhase::Started,
        acacia_input::ActionPhase::Performed,
        acacia_input::ActionPhase::Canceled,
    ] {
        let ffi = action_phase_to_ffi(phase);
        let back = action_phase_from_ffi(ffi);
        assert_eq!(phase, back);
    }
}
