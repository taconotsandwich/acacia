use std::fs;

use super::*;

fn fixture() -> (tempfile::TempDir, BundleLayout, SlotLocations) {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    (temp, layout, slot)
}

#[test]
fn receipt_and_active_state_require_the_current_schemas() {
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
    assert_eq!(read_active(&layout).unwrap(), Some(slot.id.clone()));

    let mut receipt_json = receipt.to_json();
    receipt_json["schema"] = json!(RECEIPT_SCHEMA + 1);
    fs::write(&slot.receipt_path, serde_json::to_vec(&receipt_json).unwrap()).unwrap();
    let receipt_err = read_receipt(&slot).unwrap_err();
    assert!(
        matches!(
            receipt_err,
            InstallError::UnsupportedMetadataSchema {
                label: "bundle receipt schema",
                ref path,
            } if *path == slot.receipt_path
        ),
        "{receipt_err}"
    );

    let active_json = json!({"schema": ACTIVE_SCHEMA + 1, "id": slot.id.as_str()});
    fs::write(&layout.active_path, serde_json::to_vec(&active_json).unwrap()).unwrap();
    let active_err = read_active(&layout).unwrap_err();
    assert!(
        matches!(
            active_err,
            InstallError::UnsupportedMetadataSchema {
                label: "active bundle schema",
                ref path,
            } if *path == layout.active_path
        ),
        "{active_err}"
    );
}

#[test]
fn metadata_rejects_unknown_fields_and_slot_mismatch() {
    let (_temp, _layout, slot) = fixture();
    fs::create_dir_all(&slot.slot_dir).unwrap();
    fs::write(
        &slot.receipt_path,
        serde_json::to_vec(&json!({
            "schema": RECEIPT_SCHEMA,
            "id": "other",
            "selector": "core",
            "platform": "ubuntu",
            "shape": "tree",
            "token": "1-2",
            "commands": ["acacia"],
            "legacy": true,
        }))
        .unwrap(),
    )
    .unwrap();
    let err = read_receipt(&slot).unwrap_err();
    assert!(
        matches!(
            err,
            InstallError::InvalidMetadata {
                ref path,
                reason: "metadata does not match the expected fields:",
                field: None,
            } if *path == slot.receipt_path
        ),
        "{err}"
    );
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
