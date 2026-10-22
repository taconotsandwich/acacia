// Tilemap render shader.
//
// One draw call per Tilemap entity. The CPU prep step packs the visible
// half-open rectangle of tile cells into a flat `array<vec2<u32>>` storage buffer
// and computes the matching `TilemapInfo` uniform. The vertex shader
// synthesises 6 vertices per visible cell from `@builtin(vertex_index)`
// alone.
//
// Orthogonal layers (`projection_kind == 0`): `tile_data` is row-major
// over the `[range_origin..range_origin+range_size]` bbox; cell `(gx, gy)`
// is derived from `tile_index` directly. Each cell's quad spans world
// `[origin + (gx, gy) * tw, origin + (gx+1, gy+1) * tw]`.
//
// Isometric layers (`projection_kind == 1`): `tile_data` only contains
// non-empty cells, pre-sorted back-to-front on the CPU. `cell_coords[i]`
// gives the `(gx, gy)` of cell `i`. The tile centre lives at
// `origin + ((gx - gy) * tw / 2, -(gx + gy) * th / 2)` — rows grow toward
// the viewer (down-screen), matching the flare/Tiled iso convention.
//
// Quad sizing (both projections): each tile id's quad geometry comes from
// the `tile_geom` table — `[anchor_off_x, anchor_off_y, world_w, world_h]`.
// The quad is `world_w x world_h` in world units with its anchor pixel
// pinned to the cell centre (anchor offsets are measured from the sprite
// rect's top-left in image space, +Y down). For a centred anchor on a
// cell-sized rect this reduces to `centre + (corner - 0.5) * (tw, th)`;
// oversized rects (tall iso walls, trees) draw past their cell while the
// CPU keeps painter's back-to-front order by base cell.
//
// Group 0 binding 0 = view uniform (view-projection and colour scale, shared
//                      with sprite).
// Group 1 binding 0 = TilemapInfo uniform.
// Group 1 binding 1 = visible-tile storage buffer (`array<vec2<u32>>`, length
//                      depends on projection mode).
// Group 1 binding 2 = per-tile UV lookup table (`array<vec4<f32>>`, length =
//                      info.tile_uv_count, indexed by tile id, entries are
//                      `[u_min, v_min, u_max, v_max]` in normalised atlas
//                      coordinates).
// Group 1 binding 3 = per-cell grid coords (`array<vec2<u32>>`, used only
//                      by isometric layers; orthogonal layers bind a single
//                      zero-pad entry which is never read).
// Group 1 binding 4 = per-tile quad geometry (`array<vec4<f32>>`, length =
//                      info.tile_uv_count, indexed by tile id, entries are
//                      `[anchor_off_x, anchor_off_y, world_w, world_h]` in
//                      world units).
// Group 2 binding 0 = atlas texture.
// Group 2 binding 1 = atlas sampler.

struct ViewUniform {
    view_projection: mat4x4<f32>,
    // Carries the authored colours into the output's scene-referred light,
    // where its tone map's exposure returns them.
    color_scale: f32,
};

struct TilemapInfo {
    origin: vec2<f32>,
    tile_world_size: vec2<f32>,
    range_origin: vec2<u32>,
    range_size: vec2<u32>,
    atlas_size_px: vec2<f32>,
    tile_uv_count: u32,
    projection_kind: u32,
};

const PROJECTION_ORTHOGONAL: u32 = 0u;
const PROJECTION_ISOMETRIC: u32 = 1u;

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var<uniform> info: TilemapInfo;
@group(1) @binding(1) var<storage, read> tile_data: array<vec2<u32>>;
@group(1) @binding(2) var<storage, read> tile_uvs: array<vec4<f32>>;
@group(1) @binding(3) var<storage, read> cell_coords: array<vec2<u32>>;
@group(1) @binding(4) var<storage, read> tile_geom: array<vec4<f32>>;
@group(2) @binding(0) var atlas_texture: texture_2d<f32>;
@group(2) @binding(1) var atlas_sampler: sampler;

const CELL_FLIP_HORIZONTAL: u32 = 1u;
const CELL_FLIP_VERTICAL: u32 = 2u;
const CELL_FLIP_DIAGONAL: u32 = 4u;
const CELL_OCCUPIED: u32 = 8u;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) is_empty: f32,
    // Tile rect bounds in normalised atlas coords, passed flat so the fragment
    // shader can clamp the interpolated UV inside this tile (no cross-tile
    // bleed under Nearest sampling on a gutter-less tilesheet).
    @location(2) uv_min: vec2<f32>,
    @location(3) uv_max: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VertexOutput {
    let tile_index = vid / 6u;
    let local_corner = vid % 6u;

    // Six-index triangle list per cell: (0,0)-(1,0)-(1,1) and (0,0)-(1,1)-(0,1).
    // Map the local corner index to a (cx, cy) ∈ {0, 1}^2.
    var corner_lut = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let corner = corner_lut[local_corner];

    var out: VertexOutput;

    let cell = tile_data[tile_index];
    let tile_id = cell.x;
    let cell_flags = cell.y;
    // Tile ids outside the per-tile UV table also collapse to a degenerate
    // quad — this happens when a tileset has no tile defs (count = 0) or
    // when authored data references a tile id past the tileset.
    if ((cell_flags & CELL_OCCUPIED) == 0u || tile_id >= info.tile_uv_count) {
        out.clip_position = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        out.uv = vec2<f32>(0.0, 0.0);
        out.is_empty = 1.0;
        out.uv_min = vec2<f32>(0.0, 0.0);
        out.uv_max = vec2<f32>(0.0, 0.0);
        return out;
    }

    // Resolve the cell's centre point per projection mode.
    var centre: vec2<f32>;
    if (info.projection_kind == PROJECTION_ISOMETRIC) {
        // Iso tile centre at origin + ((gx-gy)*tw/2, -(gx+gy)*th/2): rows
        // grow toward the viewer (down-screen in a +Y-up world), so cell
        // (0, 0) is the far/back corner and the CPU's ascending-(gx+gy)
        // draw order really is back-to-front.
        let gc = cell_coords[tile_index];
        let grid_x = i32(gc.x);
        let grid_y = i32(gc.y);
        let half = info.tile_world_size * 0.5;
        centre = info.origin
            + vec2<f32>(f32(grid_x - grid_y), -f32(grid_x + grid_y)) * half;
    } else {
        // Orthogonal: derive grid coords from tile_index over the visible
        // range bbox. Cell centre at `origin + (g + 0.5) * tw`.
        let range_w = info.range_size.x;
        let visible_x = tile_index % max(range_w, 1u);
        let visible_y = tile_index / max(range_w, 1u);
        let grid_x = i32(info.range_origin.x) + i32(visible_x);
        let grid_y = i32(info.range_origin.y) + i32(visible_y);
        centre = info.origin
            + (vec2<f32>(f32(grid_x), f32(grid_y)) + vec2<f32>(0.5, 0.5))
                * info.tile_world_size;
    }

    // Size the quad from the tile's geometry entry, pinning the anchor pixel
    // to the cell centre. `geom = [anchor_off_x, anchor_off_y, world_w,
    // world_h]`; anchor offsets are from the sprite rect's top-left in image
    // space (+Y down), while world +Y is up, so corner.y == 1 (world top,
    // image top) lands `anchor_off_y` above the centre.
    let geom = tile_geom[tile_id];
    let world_pos = centre
        + vec2<f32>(
            corner.x * geom.z - geom.x,
            (corner.y - 1.0) * geom.w + geom.y,
        );

    let clip = view.view_projection * vec4<f32>(world_pos, 0.0, 1.0);

    // UV: look up the per-tile rect from the storage-buffer table. Each entry
    // is `[u_min, v_min, u_max, v_max]` in normalised atlas coordinates,
    // already divided by atlas dimensions on the CPU side.
    let uv_rect = tile_uvs[tile_id];
    let uv_min = uv_rect.xy;
    let uv_max = uv_rect.zw;
    // Flip V against the corner: world +Y is up, but atlas +V is down (texture
    // row 0 is the visual top). Cell corner.y == 1 is the world-top edge, which
    // must sample the atlas-top of the tile rect (`uv_min.y`); corner.y == 0
    // (world bottom) samples `uv_max.y`. Without this flip every tile renders
    // vertically mirrored. U maps straight through.
    var sample_corner = vec2<f32>(corner.x, 1.0 - corner.y);
    // Tiled defines the forward image transform as diagonal, horizontal,
    // vertical. Texture lookup applies its inverse: vertical, horizontal,
    // diagonal. Horizontal and vertical commute, but neither commutes with
    // the diagonal axis swap.
    if ((cell_flags & CELL_FLIP_VERTICAL) != 0u) {
        sample_corner.y = 1.0 - sample_corner.y;
    }
    if ((cell_flags & CELL_FLIP_HORIZONTAL) != 0u) {
        sample_corner.x = 1.0 - sample_corner.x;
    }
    if ((cell_flags & CELL_FLIP_DIAGONAL) != 0u) {
        sample_corner = sample_corner.yx;
    }
    let uv = mix(uv_min, uv_max, sample_corner);

    out.clip_position = clip;
    out.uv = uv;
    out.is_empty = 0.0;
    out.uv_min = uv_min;
    out.uv_max = uv_max;
    return out;
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = vec3<f32>(0.0031308);
    let srgb_lo = c * 12.92;
    let srgb_hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(srgb_hi, srgb_lo, c <= cutoff);
}

struct FragmentOutput {
    @location(0) color: vec4<f32>,
#ifdef LIT_TARGET
    // The view-space normal the 2D lighting pass lights the tile with.
    @location(1) normal: vec4<f32>,
#endif
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOutput {
    if (in.is_empty > 0.5) {
        discard;
    }
    // Clamp the UV inside the tile's rect with a half-texel inset so a Nearest
    // sampler can never round a fragment across into a neighbouring atlas tile.
    // Tilesheets are packed with no gutter, so any sub-texel interpolation
    // overshoot at a cell edge would otherwise sample the adjacent tile's edge
    // texel. Mirrors the sprite shader's fragment-side clamp.
    let atlas_size = vec2<f32>(textureDimensions(atlas_texture, 0));
    let half_texel = 0.5 / max(atlas_size, vec2<f32>(1.0));
    let uv = clamp(in.uv, in.uv_min + half_texel, in.uv_max - half_texel);

    // Atlas textures are uploaded as sRGB textures. Store-time sRGB conversion
    // happens automatically only on sRGB render targets; browser canvas targets
    // can be non-sRGB, so those pipelines encode explicitly here.
    let sampled = textureSample(atlas_texture, atlas_sampler, uv);
#ifdef TARGET_NEEDS_SRGB_ENCODE
    let encoded = linear_to_srgb(sampled.rgb);
#else
#ifdef SCENE_REFERRED_TARGET
    // A scene-referred target holds linear light, which a tone map resolves.
    let encoded = sampled.rgb * view.color_scale;
#else
    let encoded = sampled.rgb;
#endif
#endif
    // The tilemap pipeline blends premultiplied (`One, OneMinusSrcAlpha`), but
    // the atlas is straight (non-premultiplied) alpha. Premultiply here so a
    // transparent texel contributes nothing -- otherwise a straight texel like
    // `(1, 1, 1, 0)` (transparent white, ~40% of a typical tilesheet) adds full
    // white to the destination, producing speckle along cutout/transition tile
    // edges. Premultiplication also makes partially-transparent edges composite
    // with a correct `over` operator.
    var out: FragmentOutput;
    out.color = vec4<f32>(encoded * sampled.a, sampled.a);
#ifdef LIT_TARGET
    // A tile is flat and faces the viewer, as a sprite without a normal map.
    out.normal = vec4<f32>(0.0, 0.0, 1.0, 1.0);
#endif
    return out;
}
