// C# wrapper for the Rust `acacia_terrain::TerrainData` asset.
//
// Spec the design notes §12 "TerrainData Asset Class" and §3 "Terrain
// Data Model". The asset is deserialised from a `*.terrain` TOML
// file via the Rust `TerrainDataLoader`; this C# shape exists so
// scripts and the editor can read the resolved configuration through
// the `Asset` base class.
//
// Properties are init-only because the runtime owns the underlying
// Rust struct — the C# side is a read-only view. The
// `LoadedFromHeader` factory mirrors the loader's validation: it
// rejects degenerate grid sizes, inverted height ranges, and
// resolutions outside the `[1, MaxResolution]` band.
#nullable enable
using System;
using System.Linq;

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// One of the two heightmap pixel formats. Mirrors the Rust
/// <c>HeightmapFormat</c> enum.
/// </summary>
public enum HeightmapFormat
{
    /// <summary>16-bit unsigned-normalised; 2 bytes/texel. Half the
    /// memory of <see cref="R32Float"/> with ~0.84 cm resolution
    /// over a 550 m range.</summary>
    R16Unorm,
    /// <summary>32-bit float; 4 bytes/texel. Use for tall worlds
    /// (flight sims, large vertical extents) where the R16 quantum
    /// is too coarse.</summary>
    R32Float,
}

/// <summary>
/// Asset descriptor for a terrain — the static configuration shared
/// by every tile in the grid. Loaded from a <c>*.terrain</c> TOML
/// file.
/// </summary>
public sealed class TerrainData
{
    /// <summary>Number of tiles along the X axis.</summary>
    public int GridWidth { get; init; }

    /// <summary>Number of tiles along the Z axis.</summary>
    public int GridHeight { get; init; }

    /// <summary>World-space edge length of a single tile in metres.</summary>
    public float TileWorldSize { get; init; }

    /// <summary>Lower bound of the per-tile heightmap range.</summary>
    public float MinHeight { get; init; }

    /// <summary>Upper bound of the per-tile heightmap range.</summary>
    public float MaxHeight { get; init; }

    /// <summary>Vertices per edge in each tile's heightmap.</summary>
    public int HeightmapResolution { get; init; }

    /// <summary>Vertices per edge in each tile's splatmap chunks.</summary>
    public int SplatmapResolution { get; init; }

    /// <summary>Pixel format for the heightmap payload.</summary>
    public HeightmapFormat HeightmapFormat { get; init; } = HeightmapFormat.R16Unorm;

    /// <summary>Material layers in order. Index = layer index in
    /// the splatmap blend. Up to <see cref="MaxLayers"/>.</summary>
    public TerrainLayer[] Layers { get; init; } = Array.Empty<TerrainLayer>();

    /// <summary>Spec-mandated cap on layer count (4 splatmaps x 4
    /// channels = 16).</summary>
    public const int MaxLayers = 16;

    /// <summary>
    /// Construct a <see cref="TerrainData"/> with the given header
    /// fields. Validates the same invariants the Rust loader
    /// enforces — inverted height range, zero resolution, etc. —
    /// and throws <see cref="ArgumentException"/> on violation so
    /// scripts authoring an asset in code surface the error.
    /// </summary>
    public static TerrainData LoadedFromHeader(
        int gridWidth,
        int gridHeight,
        float tileWorldSize,
        float minHeight,
        float maxHeight,
        int heightmapResolution,
        int splatmapResolution,
        HeightmapFormat heightmapFormat,
        TerrainLayer[]? layers = null)
    {
        if (gridWidth <= 0 || gridHeight <= 0)
            throw new ArgumentException("grid dimensions must be positive");
        if (!float.IsFinite(tileWorldSize) || tileWorldSize <= 0.0f)
            throw new ArgumentException("tile_world_size must be a positive finite number");
        if (!float.IsFinite(minHeight) || !float.IsFinite(maxHeight))
            throw new ArgumentException("height_range must be finite");
        if (minHeight >= maxHeight)
            throw new ArgumentException("height_range min must be strictly less than max");
        if (minHeight == float.MinValue)
            throw new ArgumentException("height_range min must not equal the terrain missing-height sentinel");
        if (heightmapResolution <= 0)
            throw new ArgumentException("heightmap_resolution must be positive");
        if (!IsPowerOfTwoPlusOne(heightmapResolution))
            throw new ArgumentException("heightmap_resolution must be a power of two plus one");
        if (splatmapResolution <= 0)
            throw new ArgumentException("splatmap_resolution must be positive");
        EnumGuards.ThrowIfUndefined(heightmapFormat, nameof(heightmapFormat));
        layers ??= Array.Empty<TerrainLayer>();
        if (layers.Length > MaxLayers)
            throw new ArgumentException(
                $"terrain has {layers.Length} layers, exceeds maximum of {MaxLayers}");
        foreach (TerrainLayer? layer in layers)
        {
            if (layer is null)
                throw new ArgumentException("terrain layers must not contain null entries", nameof(layers));
            ValidateLayer(layer);
        }
        return new TerrainData
        {
            GridWidth = gridWidth,
            GridHeight = gridHeight,
            TileWorldSize = tileWorldSize,
            MinHeight = minHeight,
            MaxHeight = maxHeight,
            HeightmapResolution = heightmapResolution,
            SplatmapResolution = splatmapResolution,
            HeightmapFormat = heightmapFormat,
            Layers = layers.ToArray(),
        };
    }

    internal void Validate()
    {
        if (GridWidth <= 0 || GridHeight <= 0)
            throw new ArgumentException("TerrainData grid dimensions must be positive.");
        if (!float.IsFinite(TileWorldSize) || TileWorldSize <= 0.0f)
            throw new ArgumentException("TerrainData TileWorldSize must be a positive finite number.");
        if (!float.IsFinite(MinHeight) || !float.IsFinite(MaxHeight))
            throw new ArgumentException("TerrainData height range must be finite.");
        if (MinHeight >= MaxHeight)
            throw new ArgumentException("TerrainData MinHeight must be strictly less than MaxHeight.");
        if (MinHeight == float.MinValue)
            throw new ArgumentException("TerrainData MinHeight must not equal the terrain missing-height sentinel.");
        if (HeightmapResolution <= 0 || !IsPowerOfTwoPlusOne(HeightmapResolution))
            throw new ArgumentException("TerrainData HeightmapResolution must be a power of two plus one.");
        if (SplatmapResolution <= 0)
            throw new ArgumentException("TerrainData SplatmapResolution must be positive.");
        EnumGuards.ThrowIfUndefined(HeightmapFormat, nameof(HeightmapFormat));
        if (Layers is null)
            throw new ArgumentException("TerrainData Layers must not be null.", nameof(Layers));
        if (Layers.Length > MaxLayers)
            throw new ArgumentException($"TerrainData Layers exceeds maximum of {MaxLayers}.", nameof(Layers));
        foreach (TerrainLayer? layer in Layers)
        {
            if (layer is null)
                throw new ArgumentException("TerrainData Layers must not contain null entries.", nameof(Layers));
            ValidateLayer(layer);
        }
    }

    internal static void ValidateLayer(TerrainLayer layer)
    {
        RuntimeReferenceGuards.RequireName(layer.Name, nameof(layer.Name));
        RuntimeReferenceGuards.RequireUnitInterval(layer.Roughness, nameof(layer.Roughness));
        RuntimeReferenceGuards.RequirePositive(layer.Tiling, nameof(layer.Tiling));
        RuntimeReferenceGuards.RequireUnitInterval(layer.HeightScale, nameof(layer.HeightScale));
    }

    private static bool IsPowerOfTwoPlusOne(int resolution)
    {
        if (resolution < 2)
            return false;
        int minusOne = resolution - 1;
        return (minusOne & (minusOne - 1)) == 0;
    }
}
