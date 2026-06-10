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

    // --- Terrain tile content API (FFI-backed) --------------------------
    //
    // Spec §6/§8: terrain STRUCTURE (grid size, tile size, height range,
    // formats) stays authored in the TerrainData asset. These methods let
    // a script supply tile CONTENT into that authored frame at run time.
    // A script-created tile is caller-owned: it becomes resident
    // immediately and the camera-distance streaming + GPU memory-budget
    // systems never evict it. The only exit is ReleaseTile.

    /// <summary>
    /// Create a script-owned tile at grid cell <c>(x, y)</c>, filling it
    /// with the caller-supplied content. The cell must currently be
    /// empty; the new tile becomes immediately resident
    /// (<see cref="TerrainTileState.Active"/>) regardless of camera
    /// distance.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The cell is already occupied (no silent overwrite), or the FFI
    /// rejected the request.
    /// </exception>
    public void CreateTile(int x, int y, in TerrainTileData data)
    {
        WriteTile(x, y, in data, isCreate: true, nameof(CreateTile));
    }

    /// <summary>
    /// Replace the entire content of an already-resident tile at
    /// <c>(x, y)</c>. The tile must be resident
    /// (<see cref="TerrainTileState.Loaded"/> or
    /// <see cref="TerrainTileState.Active"/>).
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The tile is not resident, or the FFI rejected the request.
    /// </exception>
    public void UpdateTile(int x, int y, in TerrainTileData data)
    {
        WriteTile(x, y, in data, isCreate: false, nameof(UpdateTile));
    }

    /// <summary>
    /// Write a sub-rectangle of world-space heights into a resident
    /// tile's heightmap. <paramref name="heights"/> is row-major and
    /// must have length <c>region.Width * region.Height</c>.
    /// </summary>
    public void WriteHeights(int x, int y, in TexelRect region, ReadOnlySpan<float> heights)
    {
        ValidateTileCoord(x, y, nameof(WriteHeights));
        ValidateRegion(in region, nameof(WriteHeights));
        long area = (long)region.Width * region.Height;
        if (heights.Length != area)
            throw new ArgumentException(
                $"Terrain.WriteHeights expects {area} heights (region {region.Width}x{region.Height}), got {heights.Length}.",
                nameof(heights));
        ValidateFinite(heights, nameof(heights));
        EnsureAttached();

        StatusCode status;
        unsafe
        {
            fixed (float* heightsPtr = heights)
            {
                status = NativeMethods.acacia_terrain_write_heights(
                    Entity.Inner, (uint)x, (uint)y,
                    (uint)region.X, (uint)region.Y, (uint)region.Width, (uint)region.Height,
                    (nint)heightsPtr, (uint)heights.Length);
            }
        }
        ThrowIfContentFailed(status, nameof(WriteHeights));
    }

    /// <summary>
    /// Read a sub-rectangle of a resident tile's heightmap into
    /// <paramref name="heights"/> as world-space values, row-major. The
    /// destination span must have length
    /// <c>region.Width * region.Height</c>.
    /// </summary>
    public void ReadHeights(int x, int y, in TexelRect region, Span<float> heights)
    {
        ValidateTileCoord(x, y, nameof(ReadHeights));
        ValidateRegion(in region, nameof(ReadHeights));
        long area = (long)region.Width * region.Height;
        if (heights.Length != area)
            throw new ArgumentException(
                $"Terrain.ReadHeights expects a destination of {area} elements (region {region.Width}x{region.Height}), got {heights.Length}.",
                nameof(heights));
        EnsureAttached();

        StatusCode status;
        unsafe
        {
            fixed (float* heightsPtr = heights)
            {
                status = NativeMethods.acacia_terrain_read_heights(
                    Entity.Inner, (uint)x, (uint)y,
                    (uint)region.X, (uint)region.Y, (uint)region.Width, (uint)region.Height,
                    (nint)heightsPtr, (uint)heights.Length);
            }
        }
        ThrowIfContentFailed(status, nameof(ReadHeights));
    }

    /// <summary>
    /// Evict a script-created tile at <c>(x, y)</c>: drop its CPU data,
    /// release its GPU slot, and remove its collider. The tile
    /// transitions to <see cref="TerrainTileState.Unloaded"/>. This is
    /// the only exit for script-created tiles; streamed tiles are
    /// managed by the camera-distance system and cannot be released.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// There is no script-created tile at the cell, or the FFI rejected
    /// the request.
    /// </exception>
    public void ReleaseTile(int x, int y)
    {
        ValidateTileCoord(x, y, nameof(ReleaseTile));
        EnsureAttached();
        StatusCode status = NativeMethods.acacia_terrain_release_tile(
            Entity.Inner, (uint)x, (uint)y);
        ThrowIfContentFailed(status, nameof(ReleaseTile));
    }

    /// <summary>
    /// Query the streaming state of the tile at grid cell <c>(x, y)</c>.
    /// A cell with no spawned tile reports
    /// <see cref="TerrainTileState.Unloaded"/>.
    /// </summary>
    public TerrainTileState GetTileState(int x, int y)
    {
        ValidateTileCoord(x, y, nameof(GetTileState));
        EnsureAttached();
        uint raw;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain_get_tile_state(
                Entity.Inner, (uint)x, (uint)y, (nint)(&raw));
        }
        ThrowIfContentFailed(status, nameof(GetTileState));
        return raw switch
        {
            0 => TerrainTileState.Unloaded,
            1 => TerrainTileState.Loading,
            2 => TerrainTileState.Loaded,
            3 => TerrainTileState.Active,
            _ => throw new InvalidOperationException(
                $"Terrain.GetTileState returned an unknown state code {raw}."),
        };
    }

    private void WriteTile(int x, int y, in TerrainTileData data, bool isCreate, string method)
    {
        ValidateTileCoord(x, y, method);
        TerrainData terrainData = GetTerrainDataOrThrow();
        int resolution = terrainData.HeightmapResolution;
        if (resolution <= 0)
            throw new InvalidOperationException(
                $"Terrain.{method} requires a loaded TerrainData with a positive heightmap resolution.");
        long texels = (long)resolution * resolution;

        if (data.Heights.Length != texels)
            throw new ArgumentException(
                $"Terrain.{method} requires {texels} heights ({resolution}x{resolution}), got {data.Heights.Length}.",
                nameof(data));
        ValidateFinite(data.Heights, $"{nameof(data)}.Heights");

        // Optional splat channel: empty, or exactly one RGBA8 splatmap
        // at the splat resolution.
        if (!data.Splats.IsEmpty)
        {
            int splatRes = terrainData.SplatmapResolution;
            long expectedSplats = (long)splatRes * splatRes * 4;
            if (data.Splats.Length != expectedSplats)
                throw new ArgumentException(
                    $"Terrain.{method} splats must be empty or one RGBA8 splatmap of {expectedSplats} bytes ({splatRes}x{splatRes}x4), got {data.Splats.Length}.",
                    nameof(data));
        }

        // Optional hole channel: empty, or resolution^2 bools.
        if (!data.Holes.IsEmpty && data.Holes.Length != texels)
            throw new ArgumentException(
                $"Terrain.{method} holes must be empty or {texels} flags ({resolution}x{resolution}), got {data.Holes.Length}.",
                nameof(data));

        EnsureAttached();

        StatusCode status;
        unsafe
        {
            fixed (float* heightsPtr = data.Heights)
            fixed (byte* splatsPtr = data.Splats)
            fixed (bool* holesPtr = data.Holes)
            {
                if (isCreate)
                {
                    status = NativeMethods.acacia_terrain_create_tile(
                        Entity.Inner, (uint)x, (uint)y,
                        (nint)heightsPtr, (uint)data.Heights.Length,
                        (nint)splatsPtr, (uint)data.Splats.Length,
                        (nint)holesPtr, (uint)data.Holes.Length);
                }
                else
                {
                    status = NativeMethods.acacia_terrain_update_tile(
                        Entity.Inner, (uint)x, (uint)y,
                        (nint)heightsPtr, (uint)data.Heights.Length,
                        (nint)splatsPtr, (uint)data.Splats.Length,
                        (nint)holesPtr, (uint)data.Holes.Length);
                }
            }
        }
        ThrowIfContentFailed(status, method);
    }

    private void ValidateTileCoord(int x, int y, string method)
    {
        if (x < 0 || y < 0)
            throw new ArgumentOutOfRangeException(
                nameof(x), $"Terrain.{method} tile coordinate must be non-negative; got ({x}, {y}).");
        int gw = GridWidth;
        int gh = GridHeight;
        if (gw > 0 && gh > 0 && (x >= gw || y >= gh))
            throw new ArgumentOutOfRangeException(
                nameof(x), $"Terrain.{method} tile coordinate ({x}, {y}) is outside the {gw}x{gh} grid.");
    }

    private void ValidateRegion(in TexelRect region, string method)
    {
        if (region.X < 0 || region.Y < 0 || region.Width <= 0 || region.Height <= 0)
            throw new ArgumentOutOfRangeException(
                nameof(region),
                $"Terrain.{method} region must have non-negative origin and positive size; got {region}.");
        int resolution = HeightmapResolution;
        if (resolution > 0)
        {
            long xEnd = (long)region.X + region.Width;
            long yEnd = (long)region.Y + region.Height;
            if (xEnd > resolution || yEnd > resolution)
                throw new ArgumentOutOfRangeException(
                    nameof(region),
                    $"Terrain.{method} region {region} exceeds the {resolution}x{resolution} tile resolution.");
        }
    }

    private static void ValidateFinite(ReadOnlySpan<float> values, string name)
    {
        for (int i = 0; i < values.Length; i++)
        {
            if (!float.IsFinite(values[i]))
                throw new ArgumentException($"{name} contains a non-finite value at index {i}.", name);
        }
    }

    private static void ThrowIfContentFailed(StatusCode status, string method)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe($"Terrain.{method} failed", status));
    }
}

/// <summary>
/// Content for a single terrain tile supplied by a script through
/// <see cref="Terrain.CreateTile"/> / <see cref="Terrain.UpdateTile"/>.
/// Spec §12: terrain STRUCTURE is authored; this is the per-tile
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

/// <summary>
/// A texel-space sub-rectangle of a tile heightmap, used by
/// <see cref="Terrain.WriteHeights"/> / <see cref="Terrain.ReadHeights"/>.
/// </summary>
/// <param name="X">Left edge in texels (0-based).</param>
/// <param name="Y">Top edge in texels (0-based).</param>
/// <param name="Width">Width in texels (must be positive).</param>
/// <param name="Height">Height in texels (must be positive).</param>
public readonly record struct TexelRect(int X, int Y, int Width, int Height);

/// <summary>
/// Streaming/residency state of a terrain tile. Mirrors the Rust
/// <c>acacia_terrain::TileState</c>; the integer values match the wire
/// encoding of <c>acacia_terrain_get_tile_state</c>.
/// </summary>
public enum TerrainTileState
{
    /// <summary>No content resident; the cell is empty.</summary>
    Unloaded = 0,

    /// <summary>Content load in flight.</summary>
    Loading = 1,

    /// <summary>Content resident in CPU memory but not yet on the GPU.</summary>
    Loaded = 2,

    /// <summary>Content resident and rendering/physics-eligible.</summary>
    Active = 3,
}
