// Hand-written P/Invoke bindings for the acacia-terrain FFI surface
// declared in `crates/acacia-scripting-ffi/src/ffi/terrain.rs`.
//
// Lives outside `NativeMethods.g.cs` because the terrain FFI is
// hand-authored and not part of the generated bindings set.

using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static partial class NativeMethods
{
    /// <summary>
    /// Try to sample the terrain surface height at a world-space
    /// (x, z) position. Writes the height and returns
    /// <c>StatusCode.Ok</c> on success; returns
    /// <c>StatusCode.InvalidArgument</c> when there is no height at
    /// that position.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_try_sample_height(
        Entity entity, float world_x, float world_z, nint out_height);

    /// <summary>
    /// Tri-state hole probe. Returns <c>1</c> for hole, <c>0</c> for
    /// solid, <c>-1</c> for OOB / dead entity / unloaded data. Unlike
    /// the sample-height sentinel, this distinguishes "no terrain
    /// here" from "terrain has a hole here".
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int acacia_terrain_is_hole(Entity entity, float world_x, float world_z);

    /// <summary>
    /// Writes the surface normal at the world (x, z) into the three
    /// out-pointers. Returns <c>StatusCode.Ok</c> on success.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_sample_normal(
        Entity entity, float world_x, float world_z,
        nint out_nx, nint out_ny, nint out_nz);

    /// <summary>
    /// Reads up to <paramref name="max_weights"/> per-layer splat
    /// weights into <paramref name="out_weights"/>. Pass
    /// <c>max_weights == 0</c> with a null pointer to probe the
    /// terrain's actual layer count. Returns the number of weights
    /// written, or <c>-1</c> on error.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int acacia_terrain_sample_splat(
        Entity entity, float world_x, float world_z,
        nint out_weights, int max_weights);

    /// <summary>
    /// Cast a ray against the terrain. Writes hit position + normal
    /// + distance into the out-pointers on hit. Returns <c>1</c> on
    /// hit, <c>0</c> on miss, <c>-1</c> on error.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int acacia_terrain_raycast(
        Entity entity,
        float origin_x, float origin_y, float origin_z,
        float direction_x, float direction_y, float direction_z,
        float max_distance, float step_size,
        nint out_hit_x, nint out_hit_y, nint out_hit_z,
        nint out_normal_x, nint out_normal_y, nint out_normal_z,
        nint out_distance);

    /// <summary>
    /// Read the terrain's `(min, max)` height range into two f32
    /// out-pointers.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_get_height_range(Entity entity, nint out_min, nint out_max);

    /// <summary>
    /// Read the terrain's grid size `(width, height)` into two u32
    /// out-pointers.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_get_grid_size(Entity entity, nint out_width, nint out_height);

    /// <summary>
    /// Returns the terrain's layer count, or <c>-1</c> on error.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int acacia_terrain_get_layer_count(Entity entity);

    /// <summary>
    /// Returns the terrain's `tile_world_size` (metres per tile
    /// edge), or <c>0.0</c> on error.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern float acacia_terrain_get_tile_world_size(Entity entity);

    // -------------------------------------------------------------
    // Authoring (write-side) FFI exports. Spec §12 "TerrainEditor".
    // Each entry mirrors one Rust authoring tool dispatched from
    // `acacia-scripting-ffi/src/ffi/terrain.rs`. The `falloff` scalar
    // selects the brush curve: 0 -> constant (sharp), 1 -> linear,
    // anything else -> smoothstep (the spec default).
    // -------------------------------------------------------------

    /// <summary>
    /// Drive every vertex inside the brush footprint toward
    /// <paramref name="target_height"/> with a single flatten step.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_editor_set_height(
        Entity entity, float world_x, float world_z,
        float brush_radius, float target_height, float falloff);

    /// <summary>
    /// Add <paramref name="delta_height"/> to every vertex inside
    /// the brush footprint (positive = raise, negative = lower).
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_editor_add_height(
        Entity entity, float world_x, float world_z,
        float brush_radius, float delta_height, float falloff);

    /// <summary>
    /// Smooth (8-neighbour blend) every vertex inside the brush
    /// footprint with the given per-step <paramref name="strength"/>
    /// in <c>[0, 1]</c>.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_editor_smooth(
        Entity entity, float world_x, float world_z,
        float brush_radius, float strength, float falloff);

    /// <summary>
    /// Pull every vertex inside the brush footprint toward
    /// <paramref name="target_height"/> by the per-step falloff
    /// curve (one stroke step = full strength).
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_editor_flatten(
        Entity entity, float world_x, float world_z,
        float brush_radius, float target_height, float falloff);

    /// <summary>
    /// Add splatmap weight to channel <paramref name="layer_index"/>
    /// inside the brush footprint, proportionally redistributing the
    /// other channels in the same RGBA splatmap byte.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_editor_paint(
        Entity entity, float world_x, float world_z,
        float brush_radius, int layer_index, float strength, float falloff);

    /// <summary>
    /// Mark (or clear when <paramref name="punch"/> is false) the
    /// hole bit at every vertex inside the brush footprint.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    [return: MarshalAs(UnmanagedType.I4)]
    internal static extern StatusCode acacia_terrain_editor_set_hole(
        Entity entity, float world_x, float world_z,
        float brush_radius,
        [MarshalAs(UnmanagedType.I1)] bool punch);

    // -------------------------------------------------------------
    // Terrain tile content FFI. Spec §12: terrain STRUCTURE stays
    // authored (TerrainData asset); these exports let a script supply
    // tile CONTENT into an authored grid cell. `heights` are
    // resolution^2 row-major world-space f32; optional `splats`
    // (RGBA8 at the splat resolution) and `holes` (resolution^2 bool)
    // pass length 0 + null for their defaults. Mirrors
    // `acacia-scripting-ffi/src/ffi/terrain.rs`.
    // -------------------------------------------------------------

    /// <summary>
    /// Fill an empty grid cell with caller-supplied content; the new
    /// tile becomes resident (Active) immediately. Returns
    /// <c>StatusCode.AlreadyExists</c> if the cell is occupied.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_create_tile(
        Entity entity, uint x, uint y,
        nint heights, uint heights_len,
        nint splats, uint splats_len,
        nint holes, uint holes_len);

    /// <summary>
    /// Whole-tile replace of a resident tile's content. Returns
    /// <c>StatusCode.InvalidHandle</c> if the tile is not resident.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_update_tile(
        Entity entity, uint x, uint y,
        nint heights, uint heights_len,
        nint splats, uint splats_len,
        nint holes, uint holes_len);

    /// <summary>
    /// Write a sub-rectangle of world-space heights into a resident
    /// tile's heightmap. <paramref name="heights"/> is
    /// <c>region_w * region_h</c> f32 row-major.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_write_heights(
        Entity entity, uint x, uint y,
        uint region_x, uint region_y, uint region_w, uint region_h,
        nint heights, uint heights_len);

    /// <summary>
    /// Read a sub-rectangle of a resident tile's heightmap into
    /// <paramref name="out_heights"/> as world-space f32 row-major.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_read_heights(
        Entity entity, uint x, uint y,
        uint region_x, uint region_y, uint region_w, uint region_h,
        nint out_heights, uint out_heights_len);

    /// <summary>
    /// Evict a script-created tile: drop its CPU data, release its GPU
    /// slot, remove its collider. Returns
    /// <c>StatusCode.InvalidHandle</c> for a streamed (non-scripted)
    /// tile or an empty cell.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_release_tile(Entity entity, uint x, uint y);

    /// <summary>
    /// Write the tile state at <c>(x, y)</c> into
    /// <paramref name="out_state"/> as a u32:
    /// <c>0 = Unloaded, 1 = Loading, 2 = Loaded, 3 = Active</c>.
    /// </summary>
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_terrain_get_tile_state(
        Entity entity, uint x, uint y, nint out_state);
}
