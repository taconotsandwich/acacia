use acacia_gpu::api::{
    BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType,
    BufferBindingType, SamplerBindingType, ShaderStages, TextureSampleType, TextureViewDimension,
};
use acacia_gpu::{GpuDevice, GpuError};

/// Group 2: heightmap (binding 0) + sampler (1) + splatmap (2) +
/// sampler (3) + layer albedo array (4) + layer normal array (5) +
/// layer sampler (6) + tile slot map storage buffer (7) + hole-mask
/// storage buffer (8). The shadow pipeline only reads bindings
/// 0, 1, 7 but binds the same layout for cross-pipeline compatibility.
///
/// Visibility is split per stage based on what the WGSL actually
/// samples (verified against `terrain_vertex.wgsl` and
/// `terrain_fragment.wgsl`):
/// - Bindings 0-1 (heightmap + sampler) are read by the vertex stage
///   for displacement and by the fragment stage for the
///   heightmap-gradient normal (central-difference around the
///   fragment world XZ).
/// - Bindings 2-6 (splatmap + layer textures + samplers) are
///   fragment-only — the splatmap blend lives in `fs_main` /
///   `fs_debug`. Tightening visibility means a future regression that
///   accidentally adds a vertex-side sample on these bindings fails
///   at pipeline-creation time instead of silently working with
///   relaxed permissions.
/// - Binding 7 (tile slot map) is the lookup table the shader uses
///   to translate `(tile_x, tile_y) -> array layer slot in
///   heightmap_tex`. Without it, multi-tile terrains sample the same
///   heightmap slot for every vertex, producing garbage past the
///   first tile. Visible to both stages because the fragment-stage
///   normal computation reuses `sample_height_multitile`, which
///   indexes the slot map per fragment.
/// - Binding 8 (hole-mask buffer) is the packed per-vertex hole bits
///   the fragment shader reads to `discard` over hole cells (spec §3
///   "Hole Mask" + §11 `TERRAIN_HOLES`). Fragment-only — the vertex
///   stage falls back to `frame.height_min` for hole vertices via
///   the existing collider sentinel, which keeps geometry stable
///   even when the discard path is skipped.
/// - Binding 9 (precomputed normal map array) is sampled by the
///   vertex stage when `frame.use_precomputed_normals == 1u`. Same
///   per-tile array-layer layout as the heightmap (one slot per
///   resident tile, indexed by `tile_slot_map`). The vertex stage
///   reads the world-space normal at the vertex's tile-UV and
///   passes it as a flat varying to the fragment, which uses it
///   instead of running the central-difference gradient. Vertex-only
///   visibility — the fragment reads the varying, not the texture
///   directly. Spec §5 / §11 `TERRAIN_PRECOMPUTED_NORMALS`. In the
///   The render pass binds the per-tile normal texture decoded from
///   the tile payload.
pub fn terrain_texture_bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("acacia.terrain.texture_bgl"),
        entries: &texture_entries(),
    })
}

pub(crate) fn terrain_fragment_texture_count() -> u32 {
    texture_entries()
        .iter()
        .filter(|entry| {
            entry.visibility.contains(ShaderStages::FRAGMENT)
                && matches!(entry.ty, BindingType::Texture { .. })
        })
        .count() as u32
}

fn texture_entries() -> [BindGroupLayoutEntry; 10] {
    let array_texture_entry = |binding: u32, visibility: ShaderStages| BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2Array,
            multisampled: false,
        },
        count: None,
    };
    let sampler_entry = |binding: u32, visibility: ShaderStages| BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    };

    let vs_fs = ShaderStages::VERTEX | ShaderStages::FRAGMENT;
    let vs = ShaderStages::VERTEX;
    let fs = ShaderStages::FRAGMENT;

    [
        array_texture_entry(0, vs_fs),
        sampler_entry(1, vs_fs),
        array_texture_entry(2, fs),
        sampler_entry(3, fs),
        array_texture_entry(4, fs),
        array_texture_entry(5, fs),
        sampler_entry(6, fs),
        BindGroupLayoutEntry {
            binding: 7,
            visibility: vs_fs,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
        BindGroupLayoutEntry {
            binding: 8,
            visibility: fs,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
        array_texture_entry(9, vs),
    ]
}

#[cfg(test)]
#[path = "../tests/pipeline/textures.rs"]
mod tests;
