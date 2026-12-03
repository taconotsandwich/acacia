use super::*;
use recording::RecordedDecoder;

fn recorded(decoder: &MidiDecoder) -> serde_json::Value {
    serde_json::to_value(decoder.recorded()).unwrap()
}

fn restore(saved: serde_json::Value, limit: usize) -> Result<MidiDecoder, AudioError> {
    let saved: RecordedDecoder = serde_json::from_value(saved).unwrap();
    let mut decoder = MidiDecoder::new(limit)?;
    saved.restore(&mut decoder)?;
    Ok(decoder)
}

fn push(decoder: &mut MidiDecoder, bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut messages = Vec::new();
    decoder.push(bytes, |message| messages.push(message.to_vec()));
    messages
}

#[test]
fn a_restored_decoder_finishes_the_saved_partial_message() {
    let mut decoder = MidiDecoder::new(8).unwrap();
    assert_eq!(push(&mut decoder, &[0x90, 60, 100, 62]), [[0x90, 60, 100]]);
    let mut restored = restore(recorded(&decoder), 8).unwrap();
    assert_eq!(restored.status(), decoder.status());
    for decoder in [&mut decoder, &mut restored] {
        assert_eq!(push(decoder, &[90, 64, 80]), [[0x90, 62, 90], [0x90, 64, 80]]);
    }
}

#[test]
fn restoring_refuses_a_saved_message_that_is_already_complete() {
    let mut decoder = MidiDecoder::new(8).unwrap();
    push(&mut decoder, &[0x90, 60]);
    let mut complete = recorded(&decoder);
    complete["bytes"] = serde_json::json!([0x90, 60, 100]);
    complete["status"]["partial_bytes"] = serde_json::json!(3);
    assert!(restore(complete, 8).is_err());
}
