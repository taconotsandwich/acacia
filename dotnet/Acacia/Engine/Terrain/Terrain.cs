// C# wrapper for the Rust `acacia_terrain::Terrain` ECS component.
//
// Spec the design notes §12 "C# API". Exposes the terrain root
// component to scripts via the standard `Component` base — read-only
// configuration (cached from the underlying `TerrainData` asset)
// plus the CPU-side sampling queries (`SampleHeight`, `SampleNormal`,
// `SampleSplat`, `IsHole`, `Raycast`).
//
// ## FFI status
//
// The hand-written shim in this file documents the spec surface and
// gives scripts a CLR-native handle. The runtime backing — round-trip
// to the Rust `Terrain` component via the bindgen-generated
// `FfiTerrain` struct and `NativeMethods.acacia_terrain_*` entries —
// lands with the engine-wide bindgen pass that registers the
// `acacia_terrain` crate's `[[types]]` / `[[functions]]` from a
// `terrain.toml` descriptor. Until then, the sampling queries throw
// <see cref="NotImplementedException"/> with a clear diagnostic
// pointing at the bindgen task; the configuration accessors return
// the cached values stored on the C# instance.
#nullable enable
using System;
using System.Numerics;

namespace Acacia.Engine.Terrain;

/// <summary>
/// Root terrain component. Spec §12 "Terrain Component Wrapper".
///
/// One instance per terrain entity. Children carry the per-tile
/// <c>TerrainTile</c> Rust component, spawned dynamically by the
/// streaming system — they do not appear in the node hierarchy at
/// authoring time.
/// </summary>
public sealed class Terrain
{
    private TerrainData? _terrainData;
    private StreamingConfig _streamingConfig = StreamingConfig.Default;
    private int _clipmapLevels = 6;
    private int _clipmapBaseResolution = 64;

    /// <summary>
    /// Reference to the terrain's <see cref="TerrainData"/> asset.
    /// Setting this swaps the cached configuration values
    /// (grid size, height range, etc.) and triggers a tile respawn
    /// on the next streaming tick.
    /// </summary>
    public TerrainData? TerrainData
    {
        get => _terrainData;
        set => _terrainData = value;
    }

    /// <summary>Cached from the loaded <see cref="TerrainData"/>.</summary>
    public int GridWidth => _terrainData?.GridWidth ?? 0;

    /// <summary>Cached from the loaded <see cref="TerrainData"/>.</summary>
    public int GridHeight => _terrainData?.GridHeight ?? 0;

    /// <summary>Cached from the loaded <see cref="TerrainData"/>.</summary>
    public float TileWorldSize => _terrainData?.TileWorldSize ?? 0.0f;

    /// <summary>Cached from the loaded <see cref="TerrainData"/>.</summary>
    public float MinHeight => _terrainData?.MinHeight ?? 0.0f;

    /// <summary>Cached from the loaded <see cref="TerrainData"/>.</summary>
    public float MaxHeight => _terrainData?.MaxHeight ?? 0.0f;

    /// <summary>Cached from the loaded <see cref="TerrainData"/>.</summary>
    public int HeightmapResolution => _terrainData?.HeightmapResolution ?? 0;

    /// <summary>Cached from the loaded <see cref="TerrainData"/>.</summary>
    public int LayerCount => _terrainData?.Layers.Length ?? 0;

    /// <summary>
    /// Number of clipmap LOD rings. Spec default: 6. Higher values
    /// extend the visible terrain at the cost of vertex count.
    /// </summary>
    public int ClipmapLevels
    {
        get => _clipmapLevels;
        set => _clipmapLevels = Math.Clamp(value, 1, 16);
    }

    /// <summary>
    /// Vertices per ring edge for the shared clipmap grid mesh.
    /// Spec default: 64.
    /// </summary>
    public int ClipmapBaseResolution
    {
        get => _clipmapBaseResolution;
        set => _clipmapBaseResolution = Math.Max(1, value);
    }

    /// <summary>
    /// Per-terrain streaming configuration. Mirrors the
    /// Rust-side <c>StreamingConfig</c> the streaming system reads
    /// each frame.
    /// </summary>
    public StreamingConfig StreamingConfig
    {
        get => _streamingConfig;
        set => _streamingConfig = value ?? StreamingConfig.Default;
    }

    /// <summary>
    /// Returns the cached <see cref="TerrainData"/> or throws if it
    /// has not been assigned yet. Convenience for sampling code
    /// that requires a loaded asset.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// Thrown when <see cref="TerrainData"/> has not been assigned.
    /// </exception>
    public TerrainData GetTerrainDataOrThrow()
    {
        return _terrainData
            ?? throw new InvalidOperationException(
                "Terrain.TerrainData has not been assigned");
    }

    // --- Queries (FFI-backed; throw until the bindgen pass lands) ---

    /// <summary>
    /// Sample the terrain height at a world-space XZ position.
    /// Returns the interpolated height, or <see cref="float.MinValue"/>
    /// if the position is outside the terrain bounds or on a hole
    /// (matches the Rapier heightfield sentinel).
    /// </summary>
    public float SampleHeight(Vector3 worldPosition)
    {
        throw NotWiredYet(nameof(SampleHeight));
    }

    /// <summary>
    /// Sample the terrain surface normal at a world-space XZ
    /// position. Returns the interpolated normal vector
    /// (<see cref="Vector3.UnitY"/> on holes or out-of-bounds).
    /// </summary>
    public Vector3 SampleNormal(Vector3 worldPosition)
    {
        throw NotWiredYet(nameof(SampleNormal));
    }

    /// <summary>
    /// Sample splatmap weights at a world-space XZ position.
    /// Returns an array of layer weights with length =
    /// <see cref="LayerCount"/>.
    /// </summary>
    public float[] SampleSplat(Vector3 worldPosition)
    {
        throw NotWiredYet(nameof(SampleSplat));
    }

    /// <summary>
    /// Check whether a world-space XZ position falls on a terrain
    /// hole.
    /// </summary>
    public bool IsHole(Vector3 worldPosition)
    {
        throw NotWiredYet(nameof(IsHole));
    }

    /// <summary>
    /// Raycast against the terrain heightmap (CPU-side, independent
    /// of physics). Returns true if the ray hits the terrain, with
    /// the hit point and normal.
    /// </summary>
    public bool Raycast(
        Vector3 origin,
        Vector3 direction,
        float maxDistance,
        out Vector3 hitPoint,
        out Vector3 hitNormal)
    {
        hitPoint = default;
        hitNormal = default;
        throw NotWiredYet(nameof(Raycast));
    }

    private static NotImplementedException NotWiredYet(string method)
    {
        return new NotImplementedException(
            $"Terrain.{method} requires the acacia_terrain bindgen pass; "
            + "the underlying Rust path is implemented in "
            + "`acacia-terrain::query` (sample_terrain_height_world_xz, "
            + "sample_normal_central_difference, sample_height_with_holes).");
    }
}
