use crate::mounted::liveness::LiveBitset;

fn collect_live(bitset: &LiveBitset) -> Vec<u32> {
    let mut out = Vec::new();
    let mut cursor = 0u32;
    while let Some(idx) = bitset.next_live_index(cursor) {
        out.push(idx);
        cursor = idx + 1;
    }
    out
}

#[test]
fn liveness_bitset_handles_word_and_summary_boundaries() {
    // 5000 slots span 79 64-bit words and 2 64-word summary words (4096 boundary).
    let total = 5000usize;
    let mut bitset = LiveBitset::all_live(total);
    let mut expected = vec![true; total];

    let park = |bitset: &mut LiveBitset, expected: &mut [bool], start: u32, len: u32| {
        bitset.set_range(start, len, false);
        for slot in start..start + len {
            expected[slot as usize] = false;
        }
    };
    let wake = |bitset: &mut LiveBitset, expected: &mut [bool], start: u32, len: u32| {
        bitset.set_range(start, len, true);
        for slot in start..start + len {
            expected[slot as usize] = true;
        }
    };

    // Clear an entire summary-word region (slots 64..4200) and a mid-word span.
    park(&mut bitset, &mut expected, 5, 59);
    park(&mut bitset, &mut expected, 64, 4136);
    park(&mut bitset, &mut expected, 4300, 699);
    bitset.set(0, false);
    expected[0] = false;
    bitset.set(4999, true);
    expected[4999] = true;

    for idx in 0..total as u32 {
        assert_eq!(bitset.is_live(idx), expected[idx as usize], "slot {idx}");
    }
    assert!(!bitset.is_live(total as u32));

    let expected_indices: Vec<u32> = expected
        .iter()
        .enumerate()
        .filter_map(|(i, &live)| live.then_some(i as u32))
        .collect();
    assert_eq!(collect_live(&bitset), expected_indices);

    // Wake single bits across word and summary boundaries and append new slots.
    wake(&mut bitset, &mut expected, 63, 2);
    bitset.set(4095, true);
    expected[4095] = true;
    bitset.set(4096, true);
    expected[4096] = true;
    bitset.push_live();
    expected.push(true);
    bitset.extend_live(130);
    expected.resize(expected.len() + 130, true);

    let expected_indices: Vec<u32> = expected
        .iter()
        .enumerate()
        .filter_map(|(i, &live)| live.then_some(i as u32))
        .collect();
    assert_eq!(collect_live(&bitset), expected_indices);
}
