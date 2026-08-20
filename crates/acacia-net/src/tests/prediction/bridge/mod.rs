use super::*;

#[test]
fn prediction_input_ack_type_id_is_stable() {
    let a = PredictionInputAck::type_id();
    let b = PredictionInputAck::type_id();
    assert_eq!(a, b);
}

#[test]
fn latest_processed_input_default_is_empty() {
    let stash = LatestProcessedInput::default();
    assert!(stash.seq.is_none());
}
