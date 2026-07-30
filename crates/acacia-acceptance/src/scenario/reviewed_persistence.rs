mod inspector;
mod rollback;
mod state;

pub(in crate::scenario) use inspector::{
    inspect_reviewed_save, inspect_save, InspectedSave, InspectedValue, ReviewedSaveError,
    REVIEWED_FORMAT, REVIEWED_SCHEMA,
};
pub(in crate::scenario) use rollback::{
    observe_rollback, qualify_rollback, RecordedLiveProjection, RecordedSlotProjection,
    RollbackExpectation, RollbackLoadOutcome, RollbackObservation, RollbackViolation,
};
pub(in crate::scenario) use state::{
    apply_slot, FixtureLoadError, LivePersistenceState, ProjectionError,
};

pub(in crate::scenario) fn decode_hex(source: &str) -> Result<Vec<u8>, String> {
    let compact = source
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect::<Vec<_>>();
    if compact.len() % 2 != 0 {
        return Err("reviewed save hex contains an incomplete byte".to_owned());
    }
    compact
        .chunks_exact(2)
        .enumerate()
        .map(|(index, pair)| {
            let high = hex_nibble(pair[0])
                .ok_or_else(|| format!("invalid reviewed save hex at byte {}", index * 2))?;
            let low = hex_nibble(pair[1])
                .ok_or_else(|| format!("invalid reviewed save hex at byte {}", index * 2 + 1))?;
            Ok((high << 4) | low)
        })
        .collect()
}

const fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}
