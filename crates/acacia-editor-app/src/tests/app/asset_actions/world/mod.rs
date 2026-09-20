use super::{asset_drag_id, asset_drag_payload};

#[test]
fn asset_drag_payload_round_trips_through_slint_data_transfer() {
    let payload = asset_drag_payload("asset-123");

    assert_eq!(asset_drag_id(&payload).as_str(), "asset-123");
}

#[test]
fn asset_drag_id_rejects_unmarked_plain_text() {
    let payload = slint::DataTransfer::from(slint::SharedString::from("asset-123"));

    assert!(asset_drag_id(&payload).is_empty());
}
