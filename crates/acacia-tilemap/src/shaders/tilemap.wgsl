// Tilemap render shader.
//
// One draw call per Tilemap entity. The tilemap's whole cell grid stays
// resident in a storage buffer, row-major over the tilemap's bounds with
// `grid_width` cells per row. The CPU only computes the visible half-open
// rectangle `[range_origin, range_origin + range_size)` of local cells and
// passes it in the `TilemapInfo` uniform. The vertex shader synthesises 6
// vertices per visible cell from `@builtin(vertex_index)` alone, reads the
// cell from the grid, and collapses empty cells to degenerate triangles.
//
// Orthogonal layers (`projection_kind == 0`): cells draw row-major over the
// visible range. Each cell's quad spans world
// `[origin + (gx, gy) * tw, origin + (gx+1, gy+1) * tw]`.
//
// Isometric layers (`projection_kind == 1`): cells draw back-to-front over
// the visible range: lower `gx + gy` first, then lower `gy`, so painter's
// blending overlaps them correctly. `iso_cell` inverts that order. The tile
// centre lives at `origin + ((gx - gy) * tw / 2, -(gx + gy) * th / 2)` —
// rows grow toward the viewer (down-screen), matching the flare/Tiled iso
// convention.
//
// Staggered (`projection_kind == 2`) and hexagonal (`projection_kind == 3`)
// layers: cells sit in offset rows (stagger axis Y) or columns (stagger axis
// X), every other line shifted half a cell right or down. `origin` is the
// first bounds cell's centre as if its line did not shift; rows step
// `(th + hex_side) / 2` down and columns `tw` right on axis Y, columns step
// `(tw + hex_side) / 2` right and rows `th` down on axis X. Staggered
// layers have a zero `hex_side`. Rows draw top to bottom; on axis X each
// row draws its raised columns before its lowered ones, so the cells nearer
// the viewer draw over the ones behind them.
//
// Quad sizing (every projection): each tile id's quad geometry comes from
// the `tile_geom` table — `[anchor_off_x, anchor_off_y, world_w, world_h]`.
// The quad is `world_w x world_h` in world units with its anchor pixel
// pinned to the cell centre (anchor offsets are measured from the sprite
// rect's top-left in image space, +Y down). For a centred anchor on a
// cell-sized rect this reduces to `centre + (corner - 0.5) * (tw, th)`;
// oversized rects (tall iso walls, trees) draw past their cell while the
// draw order keeps painter's back-to-front order by base cell.
//
// Group 0 binding 0 = view uniform (view-projection and colour scale, shared
//                      with sprite).
// Group 1 binding 0 = TilemapInfo uniform.
// Group 1 binding 1 = resident cell grid (`array<vec2<u32>>`, one
//                      `[tile_id, flags]` pair per cell of the bounds;
//                      flags bits 0-3 are the flips and occupied, bits
//                      8-15 the tint index).
// Group 1 binding 2 = per-tile UV lookup table (`array<vec4<f32>>`, length =
//                      info.tile_uv_count, indexed by tile id, entries are
//                      `[u_min, v_min, u_max, v_max]` in normalised atlas
//                      coordinates).
// Group 1 binding 3 = per-tile quad geometry (`array<vec4<f32>>`, length =
//                      info.tile_uv_count, indexed by tile id, entries are
//                      `[anchor_off_x, anchor_off_y, world_w, world_h]` in
//                      world units).
// Group 1 binding 4 = tint table (`array<vec4<f32>, 256>`, indexed by a
//                      cell's tint, entries are the linear palette color
//                      times the linear layer color).
// Group 2 binding 0 = atlas texture.
// Group 2 binding 1 = atlas sampler.
// Group 3 binding 0 = companion normal-map texture (LIT_TARGET only).
// Group 3 binding 1 = companion normal-map sampler (LIT_TARGET only).

#import "shaders/common/view_uniform.wgsl"
#import "shaders/common/color.wgsl"

struct TilemapInfo {
    origin: vec2<f32>,
    tile_world_size: vec2<f32>,
    range_origin: vec2<u32>,
    range_size: vec2<u32>,
    atlas_size_px: vec2<f32>,
    tile_uv_count: u32,
    projection_kind: u32,
    grid_width: u32,
    hex_side: f32,
    stagger: u32,
    sort_layer: u32,
};

const PROJECTION_ORTHOGONAL: u32 = 0u;
const PROJECTION_ISOMETRIC: u32 = 1u;
const PROJECTION_STAGGERED: u32 = 2u;
const PROJECTION_HEXAGONAL: u32 = 3u;

// `TilemapInfo::stagger` bits: columns alternate rather than rows, and the
// first bounds line shifts.
const STAGGER_AXIS_X: u32 = 1u;
const STAGGER_FIRST_SHIFTED: u32 = 2u;

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var<uniform> info: TilemapInfo;
@group(1) @binding(1) var<storage, read> cells: array<vec2<u32>>;
@group(1) @binding(2) var<storage, read> tile_uvs: array<vec4<f32>>;
@group(1) @binding(3) var<storage, read> tile_geom: array<vec4<f32>>;
@group(1) @binding(4) var<storage, read> tint_table: array<vec4<f32>, 256>;
@group(2) @binding(0) var atlas_texture: texture_2d<f32>;
@group(2) @binding(1) var atlas_sampler: sampler;
#ifdef LIT_TARGET
@group(3) @binding(0) var normal_texture: texture_2d<f32>;
@group(3) @binding(1) var normal_sampler: sampler;
#endif

const CELL_FLIP_HORIZONTAL: u32 = 1u;
const CELL_FLIP_VERTICAL: u32 = 2u;
const CELL_FLIP_DIAGONAL: u32 = 4u;
const CELL_OCCUPIED: u32 = 8u;
const CELL_TINT_SHIFT: u32 = 8u;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) is_empty: f32,
    // Tile rect bounds in normalised atlas coords, passed flat so the fragment
    // shader can clamp the interpolated UV inside this tile (no cross-tile
    // bleed under Nearest sampling on a gutter-less tilesheet).
    @location(2) uv_min: vec2<f32>,
    @location(3) uv_max: vec2<f32>,
    // The cell's linear tint, constant over the quad.
    @location(4) tint: vec4<f32>,
    // Packed tile flip flags, constant over the quad.
    @location(5) @interpolate(flat) cell_flags: u32,
#ifdef LIT_TARGET
    // Effective SortLayer index (0..=255), constant over the tilemap draw.
    @location(6) @interpolate(flat) sort_layer: u32,
#endif
};

// `n * (n + 1) / 2`: cells on the first `n` diagonals of a range at least
// `n` cells wide and tall.
fn triangle(n: u32) -> u32 {
    return n * (n + 1u) / 2u;
}

// Cell `i` of the first `n * (n + 1) / 2` cells in back-to-front order, where
// diagonal `d` holds `d + 1` cells: `(d - j, j)` for `j` in `0..=d`.
fn iso_corner_cell(i: u32) -> vec2<u32> {
    // Float estimate of the diagonal, then one exact step either way.
    var d = u32((sqrt(8.0 * f32(i) + 1.0) - 1.0) * 0.5);
    if (triangle(d + 1u) <= i) {
        d = d + 1u;
    }
    if (triangle(d) > i) {
        d = d - 1u;
    }
    let j = i - triangle(d);
    return vec2<u32>(d - j, j);
}

// Visible-range-local cell drawn at `i` in isometric back-to-front order:
// ascending `x + y`, then ascending `y`. With `a = min(w, h)` and
// `b = max(w, h)`, the first `a - 1` diagonals grow by one cell each, the
// next `b - a + 1` hold `a` cells each, and the last `a - 1` mirror the
// first through the range's centre.
fn iso_cell(i: u32, size: vec2<u32>) -> vec2<u32> {
    let a = min(size.x, size.y);
    let b = max(size.x, size.y);
    let corner_cells = triangle(a - 1u);
    let band_end = corner_cells + (b - a + 1u) * a;
    if (i < corner_cells) {
        return iso_corner_cell(i);
    }
    if (i < band_end) {
        let r = i - corner_cells;
        let d = a - 1u + r / a;
        let y = select(0u, d - (size.x - 1u), d > size.x - 1u) + r % a;
        return vec2<u32>(d - y, y);
    }
    let mirrored = iso_corner_cell(size.x * size.y - 1u - i);
    return size - vec2<u32>(1u) - mirrored;
}

fn is_staggered() -> bool {
    return info.projection_kind == PROJECTION_STAGGERED || info.projection_kind == PROJECTION_HEXAGONAL;
}

// Whether grid line `line` (a row on stagger axis Y, a column on axis X)
// shifts.
fn line_shifts(line: u32) -> bool {
    return ((line & 1u) == 1u) != ((info.stagger & STAGGER_FIRST_SHIFTED) != 0u);
}

// Visible-range-local cell drawn at `i` on a stagger-axis-X layer: row by
// row, each row's unshifted columns first, then its shifted ones.
fn stagger_x_cell(i: u32, size: vec2<u32>) -> vec2<u32> {
    let row = i / size.x;
    let k = i % size.x;
    // Parity of the range's first unshifted local column.
    let first = select(0u, 1u, line_shifts(info.range_origin.x));
    let unshifted = (size.x + 1u - first) / 2u;
    var x: u32;
    if (k < unshifted) {
        x = first + 2u * k;
    } else {
        x = (1u - first) + 2u * (k - unshifted);
    }
    return vec2<u32>(x, row);
}

// Centre of grid cell `grid` on a staggered or hexagonal layer.
fn stagger_centre(grid: vec2<u32>) -> vec2<f32> {
    let size = info.tile_world_size;
    let g = vec2<f32>(f32(grid.x), f32(grid.y));
    if ((info.stagger & STAGGER_AXIS_X) != 0u) {
        let start = info.origin + vec2<f32>(g.x * (size.x + info.hex_side) * 0.5, -g.y * size.y);
        return start + select(vec2<f32>(0.0), vec2<f32>(0.0, -0.5 * size.y), line_shifts(grid.x));
    }
    let start = info.origin + vec2<f32>(g.x * size.x, -g.y * (size.y + info.hex_side) * 0.5);
    return start + select(vec2<f32>(0.0), vec2<f32>(0.5 * size.x, 0.0), line_shifts(grid.y));
}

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

    // The drawn cell, local to the visible range, then to the grid.
    let range_size = max(info.range_size, vec2<u32>(1u));
    var local: vec2<u32>;
    if (info.projection_kind == PROJECTION_ISOMETRIC) {
        local = iso_cell(tile_index, range_size);
    } else if (is_staggered() && (info.stagger & STAGGER_AXIS_X) != 0u) {
        local = stagger_x_cell(tile_index, range_size);
    } else {
        local = vec2<u32>(tile_index % range_size.x, tile_index / range_size.x);
    }
    let grid = info.range_origin + local;
    let cell = cells[grid.y * info.grid_width + grid.x];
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
        out.tint = vec4<f32>(0.0, 0.0, 0.0, 0.0);
        out.cell_flags = 0u;
#ifdef LIT_TARGET
        out.sort_layer = 0u;
#endif
        return out;
    }

    // Resolve the cell's centre point per projection mode.
    let grid_x = i32(grid.x);
    let grid_y = i32(grid.y);
    var centre: vec2<f32>;
    if (info.projection_kind == PROJECTION_ISOMETRIC) {
        // Iso tile centre at origin + ((gx-gy)*tw/2, -(gx+gy)*th/2): rows
        // grow toward the viewer (down-screen in a +Y-up world), so cell
        // (0, 0) is the far/back corner and the ascending-(gx+gy) draw
        // order really is back-to-front.
        let half = info.tile_world_size * 0.5;
        centre = info.origin
            + vec2<f32>(f32(grid_x - grid_y), -f32(grid_x + grid_y)) * half;
    } else if (is_staggered()) {
        centre = stagger_centre(grid);
    } else {
        // Orthogonal: cell centre at `origin + (g + 0.5) * tw`.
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
    out.tint = tint_table[(cell_flags >> CELL_TINT_SHIFT) & 0xFFu];
    out.cell_flags = cell_flags;
#ifdef LIT_TARGET
    out.sort_layer = info.sort_layer;
#endif
    return out;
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
    let uv_center = (in.uv_min + in.uv_max) * 0.5;
    let uv_lo = min(in.uv_min + half_texel, uv_center);
    let uv_hi = max(in.uv_max - half_texel, uv_lo);
    let uv = clamp(in.uv, uv_lo, uv_hi);

    // Atlas textures are uploaded as sRGB textures. Store-time sRGB conversion
    // happens automatically only on sRGB render targets; browser canvas targets
    // can be non-sRGB, so those pipelines encode explicitly here.
    // The cell's tint multiplies the texel in linear light, as a sprite's
    // tint does.
    let sampled = textureSample(atlas_texture, atlas_sampler, uv);
    let rgb = sampled.rgb * in.tint.rgb;
    let alpha = sampled.a * in.tint.a;
#ifdef TARGET_NEEDS_SRGB_ENCODE
    let encoded = linear_to_srgb(rgb);
#else
    let encoded = rgb;
#endif
    // The tilemap pipeline blends premultiplied (`One, OneMinusSrcAlpha`), but
    // the atlas is straight (non-premultiplied) alpha. Premultiply here so a
    // transparent texel contributes nothing -- otherwise a straight texel like
    // `(1, 1, 1, 0)` (transparent white, ~40% of a typical tilesheet) adds full
    // white to the destination, producing speckle along cutout/transition tile
    // edges. Premultiplication also makes partially-transparent edges composite
    // with a correct `over` operator.
    var out: FragmentOutput;
    out.color = vec4<f32>(encoded * alpha, alpha);
#ifdef LIT_TARGET
    if (out.color.a <= 0.0 && all(out.color.rgb <= vec3<f32>(0.0))) {
        discard;
    }
    let normal_sample = textureSample(normal_texture, normal_sampler, uv);
    var n = normal_sample.rgb * 2.0 - vec3<f32>(1.0);
    // Apply Tiled's forward image transform (diagonal, horizontal, vertical)
    // to the tangent-space normal. Image +V points down while world/normal +Y
    // points up, so swapping (u, v) reflects across the main diagonal and maps
    // (nx, ny) -> (-ny, -nx).
    if ((in.cell_flags & CELL_FLIP_DIAGONAL) != 0u) {
        n = vec3<f32>(-n.y, -n.x, n.z);
    }
    if ((in.cell_flags & CELL_FLIP_HORIZONTAL) != 0u) {
        n.x = -n.x;
    }
    if ((in.cell_flags & CELL_FLIP_VERTICAL) != 0u) {
        n.y = -n.y;
    }
    var view_normal = vec3<f32>(0.0, 0.0, 1.0);
    let len_sq = dot(n, n);
    if (len_sq > 0.00000001) {
        view_normal = n * inverseSqrt(len_sq);
    }
    out.normal = vec4<f32>(view_normal, f32(in.sort_layer));
#endif
    return out;
}
