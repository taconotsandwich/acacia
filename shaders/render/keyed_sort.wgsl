// Bitonic sort of keyed entries (`acacia-render` `keyed_sort.rs`).
//
// An entry is `words` key words (1 to 4) then an index, packed as
// consecutive u32s. Entries sort ascending by their key words, most
// significant first, then by their index, so equal keys keep their index
// order and the result is the same every frame. The caller fills every
// entry past its live ones with padding (`SORT_KEY_PADDING` in
// `sort_key.wgsl`) so they sort to the end.
//
//   cs_step   one compare-and-swap pass `(j, k)` of the network over
//             `count` entries (a power of two), one dispatch per pass at its
//             own dynamic offset

// Must match `KeyedSortPass` in `keyed_sort.rs`.
struct SortPass {
    // x = j, y = k, z = count (a power of two), w = key words (1 to 4)
    info: vec4<u32>,
};

@group(0) @binding(0) var<uniform> sort_pass: SortPass;
@group(0) @binding(1) var<storage, read_write> entries: array<u32>;

// Whether the entry starting at word `a` sorts before the one at word `b`;
// each spans `stride` words, the key words then the index.
fn before(a: u32, b: u32, stride: u32) -> bool {
    for (var word = 0u; word < stride; word = word + 1u) {
        let x = entries[a + word];
        let y = entries[b + word];
        if (x != y) {
            return x < y;
        }
    }
    return false;
}

@compute @workgroup_size(64)
fn cs_step(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let j = sort_pass.info.x;
    let k = sort_pass.info.y;
    if (i >= sort_pass.info.z) {
        return;
    }
    let partner = i ^ j;
    if (partner <= i) {
        return;
    }
    let stride = sort_pass.info.w + 1u;
    let a = i * stride;
    let b = partner * stride;
    let ascending = (i & k) == 0u;
    if (before(b, a, stride) == ascending) {
        for (var word = 0u; word < stride; word = word + 1u) {
            let x = entries[a + word];
            entries[a + word] = entries[b + word];
            entries[b + word] = x;
        }
    }
}
