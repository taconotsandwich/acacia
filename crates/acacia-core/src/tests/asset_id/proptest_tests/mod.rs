use super::*;
use proptest::prelude::*;

proptest! {
    #[test]
    fn asset_id_serde_proptest(bytes in proptest::array::uniform16(0u8..=255u8)) {
        let uuid = uuid::Uuid::from_bytes(bytes);
        let original = AssetId::from_uuid(uuid);
        let displayed = original.to_string();
        let parsed: AssetId = displayed.parse().expect("Display->FromStr round-trip failed");
        prop_assert_eq!(original, parsed);
    }
}
