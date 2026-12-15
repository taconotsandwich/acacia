// C# wrapper for the Rust `acacia_terrain::Terrain3D` ECS component.
//
// Exposes the terrain root
// component to scripts: read-only configuration (read through the FFI
// from the component and its loaded `TerrainData` asset), the
// clipmap, collision and streaming settings (read and written through
// the FFI on the component), plus the CPU-side sampling queries
// (`SampleHeight`, `SampleNormal`, `SampleSplat`, `IsHole`, `Raycast`)
// wired to the generated Rust FFI exports.
//
// ## Entity attachment
//
// The wrapper is created by the native component registry for an
// entity that carries the Rust component; scripts reach it through
// `Node.TryGet<Terrain3D>()` or `Terrain3D.Of(entity)`. A wrapper whose
// entity has died gets an InvalidEntityException from sampling and
// editor APIs instead of silently querying a dangling entity.
#nullable enable

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// Content for a single terrain tile supplied by a script through
/// <see cref="Terrain3D.CreateTile"/> / <see cref="Terrain3D.UpdateTile"/>.
/// Terrain STRUCTURE is authored; this is the per-tile
/// CONTENT. A <c>ref struct</c> so the backing spans can be stack data
/// the FFI reads once, without an intermediate heap copy.
/// </summary>
public readonly ref struct TerrainTileData
{
    /// <summary>
    /// Required. World-space heights for the tile, length
    /// <c>resolution * resolution</c>, row-major. Encoded through the
    /// same path the sculpt tools use.
    /// </summary>
    public ReadOnlySpan<float> Heights { get; init; }

    /// <summary>
    /// Optional. RGBA8 splat weights at the splat resolution
    /// (<c>splatResolution * splatResolution * 4</c> bytes). Leave empty
    /// for the default single full-weight base layer.
    /// </summary>
    public ReadOnlySpan<byte> Splats { get; init; }

    /// <summary>
    /// Optional. Per-vertex hole flags, length
    /// <c>resolution * resolution</c>. Leave empty for no holes.
    /// </summary>
    public ReadOnlySpan<bool> Holes { get; init; }
}
