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
// get an InvalidEntityException from sampling and editor APIs
// instead of silently querying a dangling entity.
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
    /// the dangling default and sampling queries throw before FFI.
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
        set
        {
            if (value is not null)
            {
                value.Validate();
                if (_collisionResolution > 0 && _collisionResolution > value.HeightmapResolution)
                    throw new ArgumentOutOfRangeException(nameof(value), "CollisionResolution must not exceed the terrain heightmap resolution.");
            }
            _terrainData = value;
        }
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
        set
        {
            if (value < 1 || value > 16)
                throw new ArgumentOutOfRangeException(nameof(value), value, "ClipmapLevels must be in [1, 16].");
            _clipmapLevels = value;
        }
    }

    /// <summary>
    /// Vertices per ring edge for the shared clipmap grid mesh.
    /// Spec default: 64.
    /// </summary>
    public int ClipmapBaseResolution
    {
        get => _clipmapBaseResolution;
        set
        {
            if (value < 1)
                throw new ArgumentOutOfRangeException(nameof(value), value, "ClipmapBaseResolution must be positive.");
            _clipmapBaseResolution = value;
        }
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
    /// Out-of-envelope values throw at the API boundary so a
    /// misconfigured script cannot silently build a different
    /// collider resolution than requested.
    /// </summary>
    public int CollisionResolution
    {
        get => _collisionResolution;
        set
        {
            ValidateCollisionResolution(value);
            _collisionResolution = value;
        }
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
    /// Values written through the internal setter must be in
    /// <c>[0.0, 10.0]</c>; Rapier accepts arbitrary non-negative
    /// floats but a value above ~10.0 effectively pins the collider
    /// and almost certainly indicates an authoring mistake.
    /// </remarks>
    public float Friction
    {
        get => _friction;
        internal set
        {
            if (!float.IsFinite(value) || value < 0.0f || value > 10.0f)
                throw new ArgumentOutOfRangeException(nameof(value), value, "Friction must be finite and in [0, 10].");
            _friction = value;
        }
    }

    /// <summary>
    /// Restitution (bounciness) coefficient applied to the terrain's
    /// Rapier collider. Spec §7 <c>[physics]</c> block; default
    /// <c>0.0</c> (terrain absorbs all bounce energy by default).
    /// </summary>
    ///
    /// <remarks>
    /// READ-ONLY from C# scripts; see <see cref="Friction"/> for the
    /// rationale. Values must be in <c>[0.0, 1.0]</c>.
    /// </remarks>
    public float Restitution
    {
        get => _restitution;
        internal set => _restitution = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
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

    private void ValidateCollisionResolution(int requested)
    {
        if (requested == 0)
            return;
        if (requested < 0)
            throw new ArgumentOutOfRangeException(nameof(requested), requested, "CollisionResolution must be 0 or a positive power of two.");

        const int Min = 8;
        if (requested < Min)
            throw new ArgumentOutOfRangeException(nameof(requested), requested, $"CollisionResolution must be 0 or at least {Min}.");
        if ((requested & (requested - 1)) != 0)
            throw new ArgumentException("CollisionResolution must be a power of two.", nameof(requested));

        int heightmapRes = HeightmapResolution;
        if (heightmapRes > 0 && requested > heightmapRes)
            throw new ArgumentOutOfRangeException(nameof(requested), requested, "CollisionResolution must not exceed HeightmapResolution.");
    }

    /// <summary>
    /// Per-terrain streaming configuration. Mirrors the
    /// Rust-side <c>StreamingConfig</c> the streaming system reads
    /// each frame.
    /// </summary>
    public StreamingConfig StreamingConfig
    {
        get => _streamingConfig;
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            value.Validate();
            _streamingConfig = value;
        }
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
        TerrainData data = _terrainData
            ?? throw new InvalidOperationException(
                "Terrain.TerrainData has not been assigned");
        data.Validate();
        return data;
    }

    // --- Queries (FFI-backed) -------------------------------------------

    /// <summary>
    /// Sample the terrain height at a world-space XZ position
    /// (the Y component is ignored). Returns the bilinear-interpolated
    /// height in metres.
    ///
    /// Throws when the position is outside terrain bounds, on a hole
    /// vertex, or on a tile that has not been streamed in yet. Use
    /// <see cref="TrySampleHeight"/> for the non-throwing probe.
    /// </summary>
    public float SampleHeight(Vector3 worldPosition)
    {
        if (!TrySampleHeight(worldPosition, out float height))
            throw new InvalidOperationException("Terrain.SampleHeight failed: no terrain height at the requested position.");
        return height;
    }

    /// <summary>
    /// Try to sample the terrain height at a world-space XZ position.
    /// Returns <c>false</c> for out-of-bounds positions, hole vertices,
    /// or not-yet-streamed tiles.
    /// </summary>
    public bool TrySampleHeight(Vector3 worldPosition, out float height)
    {
        ValidateQueryPosition(worldPosition);
        EnsureAttached();
        TerrainData data = GetTerrainDataOrThrow();
        height = 0.0f;
        float sampled = 0.0f;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain_try_sample_height(
                Entity.Inner, worldPosition.X, worldPosition.Z, (nint)(&sampled));
        }
        if (status == StatusCode.Ok)
        {
            height = RequireTerrainHeight(sampled, data, nameof(TrySampleHeight));
            return true;
        }
        if (status == StatusCode.InvalidArgument)
            return false;
        throw new InvalidOperationException(NativeErrors.Describe("Terrain.TrySampleHeight failed", status));
    }

    /// <summary>
    /// Sample the terrain surface normal at a world-space XZ
    /// position. Use <see cref="TrySampleNormal"/> for the
    /// non-throwing probe.
    /// </summary>
    public Vector3 SampleNormal(Vector3 worldPosition)
    {
        if (!TrySampleNormal(worldPosition, out Vector3 normal))
            throw new InvalidOperationException("Terrain.SampleNormal failed: no terrain height at the requested position.");
        return normal;
    }

    /// <summary>
    /// Try to sample the terrain surface normal at a world-space XZ
    /// position. Returns <c>false</c> when there is no terrain height
    /// at that position.
    /// </summary>
    public bool TrySampleNormal(Vector3 worldPosition, out Vector3 normal)
    {
        if (!TrySampleHeight(worldPosition, out _))
        {
            normal = default;
            return false;
        }
        float nx = 0.0f, ny = 1.0f, nz = 0.0f;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain_sample_normal(
                Entity.Inner, worldPosition.X, worldPosition.Z,
                (nint)(&nx), (nint)(&ny), (nint)(&nz));
        }
        ThrowIfTerrainFailed(status, nameof(TrySampleNormal));
        normal = new Vector3(nx, ny, nz);
        RequireTerrainNormal(normal, nameof(TrySampleNormal));
        return true;
    }

    /// <summary>
    /// Sample splatmap weights at a world-space XZ position.
    /// Returns an array of per-layer weights in `[0, 1]` with length
    /// equal to <see cref="LayerCount"/>. Returns an empty array
    /// when the terrain has no layers. Use <see cref="TrySampleSplat"/>
    /// for the non-throwing probe.
    /// </summary>
    public float[] SampleSplat(Vector3 worldPosition)
    {
        if (!TrySampleSplat(worldPosition, out float[] weights))
            throw new InvalidOperationException("Terrain.SampleSplat failed: no terrain height at the requested position.");
        return weights;
    }

    /// <summary>
    /// Try to sample splatmap weights at a world-space XZ position.
    /// Returns <c>false</c> when there is no terrain height at that
    /// position.
    /// </summary>
    public bool TrySampleSplat(Vector3 worldPosition, out float[] weights)
    {
        if (!TrySampleHeight(worldPosition, out _))
        {
            weights = Array.Empty<float>();
            return false;
        }
        // Probe to learn how many layers actually exist on the
        // running terrain entity — the cached LayerCount may be
        // stale during streaming, and querying the FFI is the
        // authoritative source.
        int count;
        unsafe
        {
            count = NativeMethods.acacia_terrain_sample_splat(
                Entity.Inner, worldPosition.X, worldPosition.Z, 0, 0);
        }
        if (count < 0)
            throw new InvalidOperationException("Terrain.TrySampleSplat failed.");
        if (count > MaxLayers)
            throw new InvalidOperationException($"Terrain.TrySampleSplat returned {count} weights, exceeds maximum of {MaxLayers}.");
        if (count == 0)
        {
            weights = Array.Empty<float>();
            return true;
        }
        weights = new float[count];
        unsafe
        {
            fixed (float* ptr = weights)
            {
                int written = NativeMethods.acacia_terrain_sample_splat(
                    Entity.Inner, worldPosition.X, worldPosition.Z,
                    (nint)ptr, count);
                if (written < 0)
                    throw new InvalidOperationException("Terrain.TrySampleSplat failed.");
                if (written != count)
                    throw new InvalidOperationException($"Terrain.TrySampleSplat wrote {written} weights, expected {count}.");
            }
        }
        ValidateSplatWeights(weights);
        return true;
    }

    /// <summary>
    /// Check whether a world-space XZ position falls on a terrain
    /// hole. Returns <c>false</c> for solid terrain and throws for
    /// native error states.
    /// </summary>
    public bool IsHole(Vector3 worldPosition)
    {
        ValidateQueryPosition(worldPosition);
        EnsureAttached();
        int result = NativeMethods.acacia_terrain_is_hole(
            Entity.Inner, worldPosition.X, worldPosition.Z);
        return result switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException("Terrain.IsHole failed."),
        };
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
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        RuntimeReferenceGuards.RequireNonZero(direction, nameof(direction));
        RuntimeReferenceGuards.RequirePositive(maxDistance, nameof(maxDistance));
        EnsureAttached();
        TerrainData data = GetTerrainDataOrThrow();

        float hx = 0.0f, hy = 0.0f, hz = 0.0f;
        float nx = 0.0f, ny = 1.0f, nz = 0.0f;
        float dist = 0.0f;
        // Default `step_size` to the spec's per-vertex spacing
        // suggestion (`tile_world_size / heightmap_resolution`).
        // For a 256m tile at 1025 verts that's ~0.25m — fine for
        // character physics; AI / long-range queries may want a
        // larger value via a direct FFI call.
        float stepSize = data.TileWorldSize / (float)(data.HeightmapResolution - 1);
        int result = NativeMethods.acacia_terrain_raycast(
            Entity.Inner,
            origin.X, origin.Y, origin.Z,
            direction.X, direction.Y, direction.Z,
            maxDistance, stepSize,
            (nint)(&hx), (nint)(&hy), (nint)(&hz),
            (nint)(&nx), (nint)(&ny), (nint)(&nz),
            (nint)(&dist));
        if (result == 0)
        {
            hitPoint = default;
            hitNormal = default;
            return false;
        }
        if (result != 1)
            throw new InvalidOperationException("Terrain.Raycast failed.");

        hitPoint = new Vector3(hx, hy, hz);
        hitNormal = new Vector3(nx, ny, nz);
        RuntimeReferenceGuards.RequireFinite(hitPoint, nameof(hitPoint));
        RequireTerrainNormal(hitNormal, nameof(hitNormal));
        RequireTerrainHeight(hitPoint.Y, data, nameof(hitPoint));
        RuntimeReferenceGuards.RequireNonNegative(dist, nameof(dist));
        if (dist > maxDistance)
            throw new InvalidOperationException("Terrain.Raycast returned a hit beyond maxDistance.");
        return true;
    }

    internal void EnsureAttached() => EntityGuards.EnsureAlive(Entity.Inner);

    private static void ValidateQueryPosition(Vector3 worldPosition) =>
        RuntimeReferenceGuards.RequireFinite(worldPosition, nameof(worldPosition));

    private static float RequireTerrainHeight(float height, TerrainData data, string name)
    {
        RuntimeReferenceGuards.RequireFinite(height, name);
        if (height < data.MinHeight || height > data.MaxHeight)
            throw new InvalidOperationException($"{name} returned height outside TerrainData height range.");
        return height;
    }

    private static void RequireTerrainNormal(Vector3 normal, string name)
    {
        RuntimeReferenceGuards.RequireNonZero(normal, name);
    }

    private static void ValidateSplatWeights(float[] weights)
    {
        for (int i = 0; i < weights.Length; i++)
        {
            float weight = weights[i];
            if (!float.IsFinite(weight) || weight < 0.0f || weight > 1.0f)
                throw new InvalidOperationException($"Terrain.TrySampleSplat returned invalid weight at index {i}.");
        }
    }

    private static void ThrowIfTerrainFailed(StatusCode status, string method)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Terrain.{method} failed: {status}.");
    }
}
