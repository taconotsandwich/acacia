@group(0) @binding(0) var<storage, read_write> first: array<u32>;
@group(0) @binding(1) var<storage, read_write> second: array<u32>;

@compute @workgroup_size(1)
fn use_first(@builtin(global_invocation_id) id: vec3<u32>) {
    first[id.x] = first[id.x] + 10u;
}

@compute @workgroup_size(1)
fn use_second(@builtin(global_invocation_id) id: vec3<u32>) {
    second[id.x] = second[id.x] + 20u;
}
