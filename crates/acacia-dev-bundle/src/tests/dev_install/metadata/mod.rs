use std::fs;

use super::*;

fn fixture() -> (tempfile::TempDir, BundleLayout, SlotLocations) {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    (temp, layout, slot)
}

#[test]
fn receipt_and_active_state_round_trip_v1() {
    let (_temp, layout, slot) = fixture();
    let receipt = BundleReceipt {
        id: slot.id.clone(),
        selector: "acacia-core".to_string(),
        platform: InstallPlatform::Ubuntu,
        shape: BundleShape::Tree,
        token: "1-2".to_string(),
        commands: vec!["acacia".to_string()],
    };

    write_receipt_atomic(&slot, &receipt).unwrap();
    write_active_atomic(&layout, &slot.id, &receipt.token).unwrap();

    assert_eq!(read_receipt(&slot).unwrap(), receipt);
    assert_eq!(read_active(&layout).unwrap(), Some(slot.id));
}

#[test]
fn metadata_rejects_unknown_fields_and_slot_mismatch() {
    let (_temp, _layout, slot) = fixture();
    fs::create_dir_all(&slot.slot_dir).unwrap();
    fs::write(
        &slot.receipt_path,
        br#"{"schema":1,"id":"other","selector":"core","platform":"ubuntu","shape":"tree","token":"1-2","commands":["acacia"],"legacy":true}"#,
    )
    .unwrap();
    assert!(read_receipt(&slot).unwrap_err().contains("strict v1 fields"));
}

#[test]
fn valid_token_requires_two_nonempty_numeric_parts() {
    assert!(valid_token("12-34"));
    assert!(!valid_token("12"));
    assert!(!valid_token("12-"));
    assert!(!valid_token("-34"));
    assert!(!valid_token("12-34-56"));
    assert!(!valid_token("ab-34"));
    assert!(!valid_token("12-cd"));
    assert!(!valid_token(&"1".repeat(65)));
}
