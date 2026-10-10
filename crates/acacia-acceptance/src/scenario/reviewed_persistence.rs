mod driver;
mod inspector;
mod rollback;
mod state;

use std::collections::BTreeMap;

pub(crate) use driver::ReviewedPersistenceDriver;
pub use driver::{
    ReviewedPersistenceAction, ReviewedPersistenceAssertion, ReviewedPersistenceGiven,
};
pub(in crate::scenario) use inspector::{
    inspect_reviewed_save, inspect_save, InspectedSave, InspectedValue, ReviewedSaveError,
    REVIEWED_FORMAT, REVIEWED_SCHEMA,
};
pub(in crate::scenario) use rollback::{
    observe_rollback, qualify_rollback, RecordedLiveProjection, RecordedSlotProjection,
    RollbackExpectation, RollbackLoadOutcome, RollbackObservation, RollbackViolation,
};
pub(in crate::scenario) use state::{apply_slot, LivePersistenceState};
#[cfg(test)]
pub(in crate::scenario) use state::{FixtureLoadError, ProjectionError};

pub(in crate::scenario) fn expected_inspection(timestamp_unix_seconds: i64) -> InspectedSave {
    InspectedSave {
        format: REVIEWED_FORMAT,
        schema: REVIEWED_SCHEMA,
        timestamp_unix_seconds,
        metadata: reviewed_metadata(),
        fields: BTreeMap::from([
            ("health".to_owned(), InspectedValue::Int64(87)),
            (
                "inventory".to_owned(),
                InspectedValue::Array(vec![
                    InspectedValue::String("bronze-key".to_owned()),
                    InspectedValue::String("healing-herb".to_owned()),
                    InspectedValue::String("moon-shard".to_owned()),
                ]),
            ),
            (
                "level".to_owned(),
                InspectedValue::String("forest-temple".to_owned()),
            ),
            ("score".to_owned(), InspectedValue::Int64(4_200)),
        ]),
    }
}

pub(in crate::scenario) fn reviewed_metadata() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("character".to_owned(), "Aria".to_owned()),
        ("checkpoint".to_owned(), "forest-gate".to_owned()),
    ])
}

pub(in crate::scenario) fn decode_hex(source: &str) -> Result<Vec<u8>, String> {
    let compact = source
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect::<Vec<_>>();
    if compact.len() % 2 != 0 {
        return Err("reviewed save hex contains an incomplete byte".to_owned());
    }
    compact
        .as_chunks::<2>()
        .0
        .iter()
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
