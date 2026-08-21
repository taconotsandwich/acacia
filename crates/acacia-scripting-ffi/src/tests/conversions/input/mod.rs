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

#[test]
fn gamepad_model_round_trip() {
    for model in [
        acacia_input::GamepadModel::Xbox,
        acacia_input::GamepadModel::PlayStation,
        acacia_input::GamepadModel::Switch,
        acacia_input::GamepadModel::Generic,
    ] {
        let ffi = gamepad_model_to_ffi(model);
        let back = gamepad_model_from_ffi(ffi);
        assert_eq!(model, back);
    }
}
