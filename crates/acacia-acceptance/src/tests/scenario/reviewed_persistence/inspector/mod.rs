
use super::*;

fn approved_save_bytes() -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/persistence_state/artifacts/approved-save.hex");
    let encoded = std::fs::read_to_string(path).unwrap();
    crate::scenario::reviewed_persistence::decode_hex(&encoded).unwrap()
}

#[test]
fn independent_inspector_rejects_trailing_bytes() {
    let mut bytes = approved_save_bytes();
    bytes.push(0);

    assert!(matches!(
        inspect_reviewed_save(&bytes),
        Err(ReviewedSaveError::Malformed(
            InspectionError::TrailingBytes {
                context: "save container",
                count: 1,
            }
        ))
    ));
}

#[test]
fn independent_inspector_distinguishes_valid_unsupported_schema() {
    let mut bytes = approved_save_bytes();
    bytes[8..12].copy_from_slice(&(REVIEWED_SCHEMA + 1).to_le_bytes());
    let inspected = inspect_save(&bytes).unwrap();

    assert_eq!(inspected.schema, REVIEWED_SCHEMA + 1);
    assert_eq!(
        inspect_reviewed_save(&bytes),
        Err(ReviewedSaveError::UnsupportedSchema {
            expected: REVIEWED_SCHEMA,
            actual: REVIEWED_SCHEMA + 1,
        })
    );
}
