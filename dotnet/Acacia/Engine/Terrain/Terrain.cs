// C# wrapper for the Rust `acacia_terrain::Terrain` ECS component.
//
// Spec the design notes §12 "C# API". Exposes the terrain root
// component to scripts: read-only configuration (cached from the
// underlying `TerrainData` asset) plus the CPU-side sampling
// queries (`SampleHeight`, `SampleNormal`, `SampleSplat`, `IsHole`,
// `Raycast`) wired to the Rust FFI exports declared in
// `NativeMethodsTerrain.cs`.
//
// ## Entity attachment
//
// `Entity` is set by the scene loader when this component is
// instantiated against a real entity. Scripts that construct a
// `Terrain` standalone (rare; for tests or editor scratch work)
// will see the sampling queries short-circuit to the OOB sentinel
// because `Entity.Inner` is the dangling default.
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
    /// <summary>
    /// Maximum number of material layers a terrain can carry. Matches
    /// the Rust <c>acacia_terrain::MAX_LAYERS</c> constant — the
    /// backing store is 4 splatmap chunks x 4 RGBA channels, so a
    /// layer index of 16 or higher can never resolve to a real splat
    /// channel. <see cref="TerrainEditor.Paint"/> rejects out-of-range
    /// indices up front so a multi-layer paint loop cannot silently
    /// no-op against a non-existent layer.
    /// </summary>
    public const int MaxLayers = 16;

    private TerrainData? _terrainData;
    private StreamingConfig _streamingConfig = StreamingConfig.Default;
    private int _clipmapLevels = 6;
    private int _clipmapBaseResolution = 64;
    private int _collisionResolution;
    private float _friction = 1.0f;
    private float _restitution;
    private uint _collisionGroupMembership = 0xFFFFFFFFu;
    private uint _collisionGroupFilter = 0xFFFFFFFFu;

    /// <summary>
    /// The ECS entity this Terrain component is attached to. Set by
    /// the scene loader when the component is materialised against
    /// a real entity. A standalone-constructed Terrain (rare) has
    /// the dangling default and all sampling queries return the
    /// OOB sentinel.
    /// </summary>
    public EntityRef Entity { get; internal set; }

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
    /// Vertices per tile edge for the Rapier heightfield collider.
    /// Spec §7 ("Physics Integration") calls for a separately-sized
    /// physics heightfield (typically <see cref="HeightmapResolution"/> / 2)
    /// so the collider stays cheap to query and store without
    /// changing the visible mesh fidelity.
    ///
    /// Accepted values:
    /// <list type="bullet">
    ///   <item><description><c>0</c> (the default) -> "auto": the
    ///     Rust physics layer resolves it to
    ///     <see cref="HeightmapResolution"/> / 2 at collider-build
    ///     time.</description></item>
    ///   <item><description>A power-of-2 in
    ///     <c>[8, HeightmapResolution]</c>.</description></item>
    /// </list>
    ///
    /// Out-of-envelope values are clamped silently (mirroring
    /// <see cref="ClipmapBaseResolution"/>) so a misconfigured script
    /// never panics the engine:
    /// <list type="bullet">
    ///   <item><description>negative -> <c>0</c> (auto)</description></item>
    ///   <item><description><c>1..7</c> -> <c>8</c> (floor)</description></item>
    ///   <item><description>non-power-of-2 -> next-lower power of 2
    ///     in the envelope</description></item>
    ///   <item><description>over <see cref="HeightmapResolution"/>
    ///     (when known) -> <see cref="HeightmapResolution"/></description></item>
    /// </list>
    /// </summary>
    public int CollisionResolution
    {
        get => _collisionResolution;
        set => _collisionResolution = ClampCollisionResolution(value);
    }

    /// <summary>
    /// Friction coefficient applied to the terrain's Rapier collider.
    /// Spec §7 <c>[physics]</c> block; default <c>1.0</c> (higher than
    /// the generic <c>PhysicsMaterial</c> default <c>0.5</c> because
    /// terrain surfaces grip more than the typical loose object).
    /// </summary>
    ///
    /// <remarks>
    /// READ-ONLY from C# scripts: the authoritative value lives on the
    /// <see cref="TerrainData"/> asset and is wired through to the
    /// Rust-side collider at tile-activation time. The setter is
    /// <c>internal</c> so the scene loader / engine plumbing can
    /// populate the mirror; scripts that mutate this field at runtime
    /// would diverge from the underlying asset.
    ///
    /// Values written through the internal setter are clamped to
    /// <c>[0.0, 10.0]</c>; Rapier accepts arbitrary non-negative
    /// floats but a value above ~10.0 effectively pins the collider
    /// and almost certainly indicates an authoring mistake.
    /// </remarks>
    public float Friction
    {
        get => _friction;
        internal set => _friction = Math.Clamp(value, 0.0f, 10.0f);
    }

    /// <summary>
    /// Restitution (bounciness) coefficient applied to the terrain's
    /// Rapier collider. Spec §7 <c>[physics]</c> block; default
    /// <c>0.0</c> (terrain absorbs all bounce energy by default).
    /// </summary>
    ///
    /// <remarks>
    /// READ-ONLY from C# scripts; see <see cref="Friction"/> for the
    /// rationale. Values are clamped to <c>[0.0, 1.0]</c>.
    /// </remarks>
    public float Restitution
    {
        get => _restitution;
        internal set => _restitution = Math.Clamp(value, 0.0f, 1.0f);
    }

    /// <summary>
    /// Collision-group membership bitmask written onto the terrain's
    /// Rapier collider. Each bit <c>i</c> flags terrain as a member
    /// of collision layer <c>i</c>; the project-wide collision matrix
    /// (configured in <c>acacia.toml</c>) determines which other
    /// layers actually interact with terrain.
    /// </summary>
    ///
    /// <remarks>
    /// READ-ONLY from C# scripts (see <see cref="Friction"/>).
    /// Default <c>0xFFFFFFFF</c> (member of every layer).
    /// </remarks>
    public uint CollisionGroupMembership
    {
        get => _collisionGroupMembership;
        internal set => _collisionGroupMembership = value;
    }

    /// <summary>
    /// Collision-group filter bitmask companion to
    /// <see cref="CollisionGroupMembership"/>. Stored on the asset
    /// for round-tripping <c>terrain.toml</c>'s
    /// <c>[physics] collision_groups_filter</c> field; the actual
    /// per-collider filtering at runtime is the responsibility of
    /// the project-wide collision matrix.
    /// </summary>
    ///
    /// <remarks>
    /// READ-ONLY from C# scripts (see <see cref="Friction"/>).
    /// Default <c>0xFFFFFFFF</c> (collides with every layer).
    /// </remarks>
    public uint CollisionGroupFilter
    {
        get => _collisionGroupFilter;
        internal set => _collisionGroupFilter = value;
    }

    private int ClampCollisionResolution(int requested)
    {
        if (requested <= 0)
        {
            // Negative or zero -> "auto" sentinel. The Rust side
            // resolves this to `HeightmapResolution / 2`.
            return 0;
        }
        // Floor to the spec's minimum useful collider resolution.
        const int Min = 8;
        if (requested < Min)
        {
            return Min;
        }
        // Round DOWN to the nearest power of 2. A non-power-of-2
        // value would still build a heightfield on the Rust side,
        // but the spec is explicit about the power-of-2 envelope so
        // we normalise here at the API boundary.
        int pow2 = 1;
        while (pow2 * 2 <= requested)
        {
            pow2 *= 2;
        }
        // Cap at the heightmap resolution (when known) so the
        // collider never oversamples the source data. We only have
        // the cached value once `TerrainData` is loaded; before
        // then, defer the clamp to the Rust side.
        int heightmapRes = HeightmapResolution;
        if (heightmapRes > 0 && pow2 > heightmapRes)
        {
            return heightmapRes;
        }
        return pow2;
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

    // --- Queries (FFI-backed) -------------------------------------------

    /// <summary>
    /// Sample the terrain height at a world-space XZ position
    /// (the Y component is ignored). Returns the bilinear-interpolated
    /// height in metres, or <see cref="float.MinValue"/> if the
    /// position is outside the terrain bounds, on a hole vertex, or
    /// on a tile that has not been streamed in yet (matches the
    /// Rapier heightfield sentinel).
    /// </summary>
    public float SampleHeight(Vector3 worldPosition)
    {
        return NativeMethods.acacia_terrain_sample_height(
            Entity.Inner, worldPosition.X, worldPosition.Z);
    }

    /// <summary>
    /// Sample the terrain surface normal at a world-space XZ
    /// position. Returns the interpolated normal vector
    /// (<see cref="Vector3.UnitY"/> on holes or out-of-bounds).
    /// </summary>
    public unsafe Vector3 SampleNormal(Vector3 worldPosition)
    {
        float nx = 0.0f, ny = 1.0f, nz = 0.0f;
        NativeMethods.acacia_terrain_sample_normal(
            Entity.Inner, worldPosition.X, worldPosition.Z,
            (nint)(&nx), (nint)(&ny), (nint)(&nz));
        return new Vector3(nx, ny, nz);
    }

    /// <summary>
    /// Sample splatmap weights at a world-space XZ position.
    /// Returns an array of per-layer weights in `[0, 1]` with length
    /// equal to <see cref="LayerCount"/>. Returns an empty array
    /// when the terrain has no layers, when the entity is dead, or
    /// when the underlying data has not loaded.
    /// </summary>
    public unsafe float[] SampleSplat(Vector3 worldPosition)
    {
        // Probe to learn how many layers actually exist on the
        // running terrain entity — the cached LayerCount may be
        // stale during streaming, and querying the FFI is the
        // authoritative source.
        int count = NativeMethods.acacia_terrain_sample_splat(
            Entity.Inner, worldPosition.X, worldPosition.Z, 0, 0);
        if (count <= 0)
        {
            return Array.Empty<float>();
        }
        var weights = new float[count];
        fixed (float* ptr = weights)
        {
            int written = NativeMethods.acacia_terrain_sample_splat(
                Entity.Inner, worldPosition.X, worldPosition.Z,
                (nint)ptr, count);
            if (written < 0)
            {
                return Array.Empty<float>();
            }
        }
        return weights;
    }

    /// <summary>
    /// Check whether a world-space XZ position falls on a terrain
    /// hole. Returns <c>false</c> for OOB / dead entity / unloaded
    /// data — use <see cref="SampleHeight"/> returning
    /// <see cref="float.MinValue"/> to detect the OOB case.
    /// </summary>
    public bool IsHole(Vector3 worldPosition)
    {
        return NativeMethods.acacia_terrain_is_hole(
            Entity.Inner, worldPosition.X, worldPosition.Z) == 1;
    }

    /// <summary>
    /// Raycast against the terrain heightmap (CPU-side, independent
    /// of physics). Returns true if the ray hits the terrain, with
    /// the hit point and normal written into the out parameters.
    /// </summary>
    public unsafe bool Raycast(
        Vector3 origin,
        Vector3 direction,
        float maxDistance,
        out Vector3 hitPoint,
        out Vector3 hitNormal)
    {
        float hx = 0.0f, hy = 0.0f, hz = 0.0f;
        float nx = 0.0f, ny = 1.0f, nz = 0.0f;
        float dist = 0.0f;
        // Default `step_size` to the spec's per-vertex spacing
        // suggestion (`tile_world_size / heightmap_resolution`).
        // For a 256m tile at 1025 verts that's ~0.25m — fine for
        // character physics; AI / long-range queries may want a
        // larger value via a direct FFI call.
        float stepSize = (TileWorldSize > 0.0f && HeightmapResolution > 1)
            ? TileWorldSize / (float)(HeightmapResolution - 1)
            : 0.5f;
        int result = NativeMethods.acacia_terrain_raycast(
            Entity.Inner,
            origin.X, origin.Y, origin.Z,
            direction.X, direction.Y, direction.Z,
            maxDistance, stepSize,
            (nint)(&hx), (nint)(&hy), (nint)(&hz),
            (nint)(&nx), (nint)(&ny), (nint)(&nz),
            (nint)(&dist));
        hitPoint = new Vector3(hx, hy, hz);
        hitNormal = new Vector3(nx, ny, nz);
        return result == 1;
    }
}
