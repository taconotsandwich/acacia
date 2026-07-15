use super::*;

// ---------------------------------------------------------------------------
// 1) Snapshot test: lock the wire format of a canonical Health delta.
// ---------------------------------------------------------------------------

#[test]
fn replicated_derive_snapshot_health_full_encode() {
    let h = Health {
        current: 100.0,
        max: 100.0,
    };
    let full = h.encode_full();
    // Lock the bincode-default encoding: two little-endian f32s.
    // bincode 1.x default fixed-int encoding writes f32 as 4 bytes LE.
    assert_eq!(
        full.len(),
        8,
        "two f32s = 8 bytes; got {} bytes",
        full.len()
    );
    // 100.0_f32 = 0x42c80000 LE -> [0x00, 0x00, 0xc8, 0x42].
    let expected: [u8; 8] = [
        0x00, 0x00, 0xc8, 0x42, // current
        0x00, 0x00, 0xc8, 0x42, // max
    ];
    assert_eq!(full.as_slice(), expected.as_slice());

    // And decode round-trips.
    let decoded = Health::decode_full(&full).expect("decode_full");
    assert_eq!(decoded, h);
}

#[test]
fn replicated_derive_snapshot_health_delta_one_field() {
    let base = Health {
        current: 100.0,
        max: 100.0,
    };
    let after = Health {
        current: 50.0,
        max: 100.0,
    };
    let delta = after.encode_delta(&base).expect("delta should be Some");
    // Layout: 1-byte mask (2 fields fit in 1 byte) + 4 bytes for changed
    // field `current` (50.0_f32). Field 0 is `current` -> bit 0 set -> mask 0x01.
    // 50.0_f32 = 0x42480000 LE -> [0x00, 0x00, 0x48, 0x42].
    assert_eq!(
        delta.len(),
        1 + 4,
        "mask byte + one f32; got {}",
        delta.len()
    );
    let expected: [u8; 5] = [0x01, 0x00, 0x00, 0x48, 0x42];
    assert_eq!(delta.as_slice(), expected.as_slice());
}

#[test]
fn replicated_derive_delta_none_when_equal() {
    let h = Health {
        current: 100.0,
        max: 100.0,
    };
    let same = h.clone();
    assert!(h.encode_delta(&same).is_none());
}

// ---------------------------------------------------------------------------
// 2) Round-trip property test.
// ---------------------------------------------------------------------------

#[cfg(not(target_arch = "wasm32"))]
use proptest::prelude::*;

#[cfg(not(target_arch = "wasm32"))]
proptest! {
    #[test]
    fn replicated_delta_round_trip(
        base_current in -1000.0f32..1000.0f32,
        base_max in 1.0f32..1000.0f32,
        new_current in -1000.0f32..1000.0f32,
        new_max in 1.0f32..1000.0f32,
    ) {
        let base = Health { current: base_current, max: base_max };
        let new = Health { current: new_current, max: new_max };
        let delta = new.encode_delta(&base);
        let mut applied = base.clone();
        if let Some(delta) = delta {
            applied.apply_delta(&delta).expect("apply_delta");
        }
        // After applying the delta to the baseline, we should land on `new`.
        prop_assert_eq!(applied, new);
    }
}
