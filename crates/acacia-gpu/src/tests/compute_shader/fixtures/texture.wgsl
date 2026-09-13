@group(0) @binding(0) var source_tex: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> output: array<u32>;

@compute @workgroup_size(1)
fn main() {
    let dims = textureDimensions(source_tex);
    output[0u] = dims.x;
    output[1u] = dims.y;
}
