// Key words for the keyed sort (`keyed_sort.wgsl`).
//
// Imported by the kernels that write a sort's entries. Key words sort
// ascending as unsigned integers; invert a word (`~`) to sort it descending.

// Every word of an unused entry, key and index alike, so it sorts last.
const SORT_KEY_PADDING: u32 = 0xffffffffu;

// A float as a key word with the same order (`f32::total_cmp`).
fn sort_key_f32(value: f32) -> u32 {
    let bits = bitcast<u32>(value);
    if ((bits & 0x80000000u) != 0u) {
        return ~bits;
    }
    return bits | 0x80000000u;
}
