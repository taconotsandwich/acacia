@group(0) @binding(0) var<storage, read_write> first: array<u32>;
@group(0) @binding(1) var<storage, read_write> second: array<u32>;

fn write_first() {
    first[0u] = first[0u] + 30u;
}

@compute @workgroup_size(1)
fn use_first_indirectly() {
    write_first();
}

@compute @workgroup_size(1)
fn use_second(@builtin(global_invocation_id) id: vec3<u32>) {
    second[id.x] = second[id.x] + 40u;
}
