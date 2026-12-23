// C# twin of the Rust `acacia_terrain::TerrainTileContent`: the content a
// script supplies for one terrain tile.
#nullable enable

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// Content for a single terrain tile supplied by a script through
/// <see cref="Terrain3D.CreateTile"/> / <see cref="Terrain3D.UpdateTile"/>.
/// Terrain STRUCTURE is authored; this is the per-tile
/// CONTENT. A <c>ref struct</c> so the backing spans can be stack data
/// the FFI reads once, without an intermediate heap copy.
/// </summary>
public readonly ref struct TerrainTileContent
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
