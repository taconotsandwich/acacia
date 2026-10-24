// sky/capture_sh.wgsl - The captured cube's irradiance projected to L2
// spherical harmonics, in two steps. Each workgroup of `cs_tiles` sums one
// tile of a face: each texel's radiance times its solid angle and each basis
// polynomial of `common/sh_l2.wgsl`. One workgroup of `cs_sum` then
// sums the tiles and folds in each band's constants, so the coefficients'
// value along a unit normal is what a white Lambertian surface facing it
// reflects, in cd/m^2: the irradiance over pi.

#import "../common/constants.wgsl"
#import "../common/cube_face.wgsl"
#import "../common/sh_l2.wgsl"

struct ShL2 {
    // The colour of each coefficient in xyz.
    coefficients: array<vec4<f32>, 9>,
};

// The threads of either step's workgroups, and the texels across a tile:
// each thread of `cs_tiles` sums two by two of them.
const THREADS: u32 = 64u;
const TILE_TEXELS: u32 = 16u;

// Each coefficient's basis constant squared times its band's share of the
// cosine lobe, over pi: 1, 2/3 and 1/4 of the band's projection.
const FOLD = array<f32, 9>(
    1.0 / (4.0 * PI),
    1.0 / (2.0 * PI),
    1.0 / (2.0 * PI),
    1.0 / (2.0 * PI),
    15.0 / (16.0 * PI),
    15.0 / (16.0 * PI),
    5.0 / (64.0 * PI),
    15.0 / (16.0 * PI),
    15.0 / (64.0 * PI),
);

// The faces are sampled at their texels' centres, nearest, rather than
// loaded: a bounds-checked load from an arrayed texture does not survive the
// Vulkan bake's reflection.
@group(0) @binding(0) var capture: texture_2d_array<f32>;
@group(0) @binding(1) var nearest: sampler;
// One sum per tile, face by face and row by row.
@group(0) @binding(2) var<storage, read_write> tiles: array<ShL2>;
@group(0) @binding(3) var<storage, read_write> sh: ShL2;

var<workgroup> shares: array<array<vec3<f32>, 9>, THREADS>;

// Leave the sum of every thread's share in the first thread's, `index`
// being this thread's.
fn sum_shares(index: u32) {
    for (var stride = THREADS / 2u; stride > 0u; stride /= 2u) {
        workgroupBarrier();
        if index < stride {
            for (var k = 0u; k < 9u; k++) {
                shares[index][k] += shares[index + stride][k];
            }
        }
    }
}

@compute @workgroup_size(8, 8, 1)
fn cs_tiles(
    @builtin(workgroup_id) tile: vec3<u32>,
    @builtin(num_workgroups) tile_count: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) index: u32,
) {
    let size = textureDimensions(capture).x;
    let first = tile.xy * TILE_TEXELS + local.xy * 2u;
    var share: array<vec3<f32>, 9>;
    for (var corner = 0u; corner < 4u; corner++) {
        let texel = first + vec2<u32>(corner & 1u, corner >> 1u);
        if any(texel >= vec2<u32>(size)) {
            continue;
        }
        let centre = (vec2<f32>(texel) + 0.5) / f32(size);
        let uv = centre * 2.0 - 1.0;
        // The texel's solid angle: its area on the face, 2 / size across,
        // seen from the cube's centre at distance sqrt(1 + |uv|^2).
        let distance_squared = 1.0 + dot(uv, uv);
        let solid_angle = 4.0 / (f32(size * size) * distance_squared * sqrt(distance_squared));
        let radiance = textureSampleLevel(capture, nearest, centre, tile.z, 0.0).rgb * solid_angle;
        var basis = sh_l2_basis(cube_face_direction(tile.z, uv));
        for (var k = 0u; k < 9u; k++) {
            share[k] += radiance * basis[k];
        }
    }
    shares[index] = share;
    sum_shares(index);
    if index == 0u {
        let at = (tile.z * tile_count.y + tile.y) * tile_count.x + tile.x;
        for (var k = 0u; k < 9u; k++) {
            tiles[at].coefficients[k] = vec4<f32>(shares[0][k], 0.0);
        }
    }
}

@compute @workgroup_size(64, 1, 1)
fn cs_sum(@builtin(local_invocation_index) index: u32) {
    var share: array<vec3<f32>, 9>;
    for (var at = index; at < arrayLength(&tiles); at += THREADS) {
        for (var k = 0u; k < 9u; k++) {
            share[k] += tiles[at].coefficients[k].xyz;
        }
    }
    shares[index] = share;
    sum_shares(index);
    if index == 0u {
        var fold = FOLD;
        for (var k = 0u; k < 9u; k++) {
            sh.coefficients[k] = vec4<f32>(shares[0][k] * fold[k], 0.0);
        }
    }
}
