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
using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// Root terrain component.
///
/// One instance per terrain entity. Children carry the per-tile
/// <c>TerrainTile</c> Rust component, spawned dynamically by the
/// streaming system — they do not appear in the node hierarchy at
/// authoring time.
/// </summary>
public sealed partial class Terrain3D : Component3D
{
    /// <summary>
    /// Maximum number of material layers a terrain can carry. Matches
    /// the Rust <c>acacia_terrain::MAX_LAYERS</c> constant — the
    /// backing store is 4 splatmap chunks x 4 RGBA channels, so a
    /// layer index of 16 or higher can never resolve to a real splat
    /// channel. <c>Terrain3DEditor.Paint</c> rejects out-of-range
    /// indices up front so a multi-layer paint loop cannot silently
    /// no-op against a non-existent layer.
    /// </summary>
    public static int MaxLayers => 16;

    internal Terrain3D(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform3D = Transform3D.For(entity);
    }

    /// <summary>Return the entity's native Terrain3D wrapper, throwing if absent.</summary>
    public static Terrain3D Of(Entity entity) =>
        ComponentRegistry.TryGet<Terrain3D>(entity, out var terrain)
            ? terrain!
            : throw new InvalidOperationException("Entity does not have a Terrain3D component.");

    // The configuration below is read from the native component on every
    // access, so it always matches what the sampling queries use. Each read
    // throws InvalidEntityException for a dead entity and
    // InvalidOperationException when the value is unavailable.

    /// <summary>Number of tiles along the X axis.</summary>
    public int GridWidth => ReadGridSize().Width;

    /// <summary>Number of tiles along the Z axis.</summary>
    public int GridHeight => ReadGridSize().Height;

    /// <summary>World-space edge length of a single tile in metres.</summary>
    public float TileWorldSize
    {
        get
        {
            EnsureAttached();
            float size = NativeMethods.acacia_terrain3d_get_tile_world_size(Entity);
            if (!float.IsFinite(size) || size <= 0.0f)
                throw new InvalidOperationException(
                    "Terrain3D.TileWorldSize failed: the entity has no Terrain3D component."
                );
            return size;
        }
    }

    /// <summary>Lower bound of the loaded <see cref="TerrainDataAsset"/> height range.</summary>
    public float MinHeight => ReadHeightRange().Min;

    /// <summary>Upper bound of the loaded <see cref="TerrainDataAsset"/> height range.</summary>
    public float MaxHeight => ReadHeightRange().Max;

    /// <summary>Texels per tile edge in the loaded <see cref="TerrainDataAsset"/> heightmaps.</summary>
    public int HeightmapResolution => ReadResolutions().Heightmap;

    /// <summary>Texels per tile edge in the loaded <see cref="TerrainDataAsset"/> splatmaps.</summary>
    public int SplatmapResolution => ReadResolutions().Splatmap;

    /// <summary>Number of material layers on the loaded <see cref="TerrainDataAsset"/>.</summary>
    public int LayerCount
    {
        get
        {
            EnsureAttached();
            int count = NativeMethods.acacia_terrain3d_get_layer_count(Entity);
            if (count < 0)
                throw new InvalidOperationException(
                    "Terrain3D.LayerCount failed: the entity has no Terrain3D component or its TerrainData is not "
                        + "loaded."
                );
            return count;
        }
    }

    private (int Width, int Height) ReadGridSize()
    {
        EnsureAttached();
        uint width = 0,
            height = 0;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain3d_get_grid_size(Entity, (nint)(&width), (nint)(&height));
        }
        ThrowIfContentFailed(status, "GridSize");
        return (checked((int)width), checked((int)height));
    }

    private (float Min, float Max) ReadHeightRange()
    {
        EnsureAttached();
        float min = 0.0f,
            max = 0.0f;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain3d_get_height_range(Entity, (nint)(&min), (nint)(&max));
        }
        ThrowIfContentFailed(status, "HeightRange");
        return (min, max);
    }

    private (int Heightmap, int Splatmap) ReadResolutions()
    {
        EnsureAttached();
        uint heightmap = 0,
            splatmap = 0;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain3d_get_resolutions(Entity, (nint)(&heightmap), (nint)(&splatmap));
        }
        ThrowIfContentFailed(status, "Resolutions");
        return (checked((int)heightmap), checked((int)splatmap));
    }

    // The clipmap, collision and streaming settings below read and write
    // the native component, so they always match what the renderer, the
    // physics sync and the streaming system use.

    /// <summary>
    /// Number of clipmap LOD rings. Default: 6. Higher values
    /// extend the visible terrain at the cost of vertex count. A write
    /// takes effect on the next rendered frame.
    /// </summary>
    public int ClipmapLevels
    {
        get => checked((int)ReadSettings().ClipmapLevels);
        set
        {
            if (value < 1 || value > 16)
                throw new ArgumentOutOfRangeException(nameof(value), value, "ClipmapLevels must be in [1, 16].");
            var settings = ReadSettings();
            settings.ClipmapLevels = (uint)value;
            WriteSettings(settings);
        }
    }

    /// <summary>
    /// Vertices per ring edge for the shared clipmap grid mesh.
    /// Default: 64. A write takes effect on the next rendered
    /// frame.
    /// </summary>
    public int ClipmapBaseResolution
    {
        get => checked((int)ReadSettings().ClipmapBaseResolution);
        set
        {
            if (value < 2 || value > 1024)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "ClipmapBaseResolution must be in [2, 1024]."
                );
            var settings = ReadSettings();
            settings.ClipmapBaseResolution = (uint)value;
            WriteSettings(settings);
        }
    }

    /// <summary>
    /// Vertices per tile edge for the Rapier heightfield collider.
    /// The physics heightfield is sized separately
    /// (typically <see cref="HeightmapResolution"/> / 2)
    /// so the collider stays cheap to query and store without
    /// changing the visible mesh fidelity.
    ///
    /// Accepted values:
    /// <list type="bullet">
    ///   <item><description><c>0</c> (the default) -> "auto": the
    ///     collider uses the terrain asset's collision resolution, or
    ///     <see cref="HeightmapResolution"/> / 2 when the asset leaves
    ///     it at 0.</description></item>
    ///   <item><description>A power-of-2 in
    ///     <c>[8, HeightmapResolution]</c>.</description></item>
    /// </list>
    ///
    /// Out-of-envelope values throw at the API boundary so a
    /// misconfigured script cannot silently build a different
    /// collider resolution than requested. A write applies to tile
    /// colliders built after it; colliders already in the physics
    /// world keep their resolution.
    /// </summary>
    public int CollisionResolution
    {
        get => checked((int)ReadSettings().CollisionResolution);
        set
        {
            ValidateCollisionResolution(value);
            var settings = ReadSettings();
            settings.CollisionResolution = (uint)value;
            WriteSettings(settings);
        }
    }

    // The collider material and collision filter below are read-only: they
    // come from the loaded TerrainData asset, which the physics sync applies
    // to every tile collider and which scripts cannot change.

    /// <summary>
    /// Friction coefficient applied to the terrain's Rapier collider.
    /// Default <c>1.0</c> (higher than
    /// the generic <c>PhysicsMaterial</c> default <c>0.5</c> because
    /// terrain surfaces grip more than the typical loose object).
    /// </summary>
    public float Friction => ReadPhysics().Friction;

    /// <summary>
    /// Restitution (bounciness) coefficient applied to the terrain's
    /// Rapier collider. Default
    /// <c>0.0</c> (terrain absorbs all bounce energy by default).
    /// </summary>
    public float Restitution => ReadPhysics().Restitution;

    /// <summary>
    /// Collision filter written onto every tile collider of the terrain:
    /// the layers the terrain belongs to (<c>Membership</c>) and the
    /// layers it collides with (<c>Mask</c>).
    /// </summary>
    public CollisionFilter CollisionFilter
    {
        get
        {
            FfiTerrainPhysics physics = ReadPhysics();
            return new(physics.CollisionMembership, physics.CollisionMask);
        }
    }

    private FfiTerrainPhysics ReadPhysics()
    {
        EnsureAttached();
        FfiTerrainPhysics physics = default;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain3d_get_physics(Entity, (nint)(&physics));
        }
        ThrowIfContentFailed(status, "Physics");
        return physics;
    }

    private void ValidateCollisionResolution(int requested)
    {
        if (requested == 0)
            return;
        if (requested < 0)
            throw new ArgumentOutOfRangeException(
                nameof(requested),
                requested,
                "CollisionResolution must be 0 or a positive power of two."
            );

        const int min = 8;
        if (requested < min)
            throw new ArgumentOutOfRangeException(
                nameof(requested),
                requested,
                $"CollisionResolution must be 0 or at least {min}."
            );
        if ((requested & (requested - 1)) != 0)
            throw new ArgumentException("CollisionResolution must be a power of two.", nameof(requested));

        int heightmapRes = HeightmapResolution;
        if (heightmapRes > 0 && requested > heightmapRes)
            throw new ArgumentOutOfRangeException(
                nameof(requested),
                requested,
                "CollisionResolution must not exceed HeightmapResolution."
            );
    }

    /// <summary>
    /// Per-terrain streaming configuration: a snapshot of the native
    /// <c>StreamingConfig</c> the streaming system reads each tick.
    /// Assigning a new value writes it back and takes effect on the
    /// next streaming tick.
    /// </summary>
    public StreamingConfig StreamingConfig
    {
        get
        {
            var settings = ReadSettings();
            return new StreamingConfig
            {
                LoadDistance = settings.LoadDistance,
                HysteresisMargin = settings.HysteresisMargin,
                MemoryBudgetMb = (int)Math.Min(settings.MemoryBudgetMb, int.MaxValue),
                MaxConcurrentLoads = (int)Math.Min(settings.MaxConcurrentLoads, int.MaxValue),
                MipStreaming = settings.MipStreaming != 0,
            };
        }
        set
        {
            _ = value.UnloadDistance;
            var settings = ReadSettings();
            settings.LoadDistance = value.LoadDistance;
            settings.HysteresisMargin = value.HysteresisMargin;
            settings.MemoryBudgetMb = (uint)value.MemoryBudgetMb;
            settings.MaxConcurrentLoads = (uint)value.MaxConcurrentLoads;
            settings.MipStreaming = value.MipStreaming ? (byte)1 : (byte)0;
            WriteSettings(settings);
        }
    }

    private FfiTerrainSettings ReadSettings()
    {
        EnsureAttached();
        FfiTerrainSettings settings = default;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain3d_get_settings(Entity, (nint)(&settings));
        }
        ThrowIfContentFailed(status, "Settings");
        return settings;
    }

    private void WriteSettings(FfiTerrainSettings settings)
    {
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain3d_set_settings(Entity, (nint)(&settings));
        }
        Terrain3DException.ThrowIfFailed(status, "Terrain3D.Settings failed");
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
            throw new InvalidOperationException(
                "Terrain3D.SampleHeight failed: no terrain height at the requested position."
            );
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
        height = 0.0f;
        float sampled = 0.0f;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain3d_try_sample_height(
                Entity,
                worldPosition.X,
                worldPosition.Z,
                (nint)(&sampled)
            );
        }
        if (status == StatusCode.Ok)
        {
            height = RequireTerrainHeight(sampled, nameof(TrySampleHeight));
            return true;
        }
        if (status == StatusCode.InvalidArgument)
            return false;
        throw new InvalidOperationException(NativeErrors.Describe("Terrain3D.TrySampleHeight failed", status));
    }

    /// <summary>
    /// Sample the terrain surface normal at a world-space XZ
    /// position. Use <see cref="TrySampleNormal"/> for the
    /// non-throwing probe.
    /// </summary>
    public Vector3 SampleNormal(Vector3 worldPosition)
    {
        if (!TrySampleNormal(worldPosition, out Vector3 normal))
            throw new InvalidOperationException(
                "Terrain3D.SampleNormal failed: no terrain height at the requested position."
            );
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
        float nx = 0.0f,
            ny = 1.0f,
            nz = 0.0f;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain3d_sample_normal(
                Entity,
                worldPosition.X,
                worldPosition.Z,
                (nint)(&nx),
                (nint)(&ny),
                (nint)(&nz)
            );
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
            throw new InvalidOperationException(
                "Terrain3D.SampleSplat failed: no terrain height at the requested position."
            );
        return weights;
    }

    // from the component and its loaded `TerrainData` asset) plus the CPU-side sampling
    // queries (`SampleHeight`, `SampleNormal`, `SampleSplat`, `IsHole`,
    // `Raycast`) wired to the generated Rust FFI exports.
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
        // Probe to learn how many weights the native sample writes
        // for this position before sizing the destination.
        int count;
        unsafe
        {
            count = NativeMethods.acacia_terrain3d_sample_splat(Entity, worldPosition.X, worldPosition.Z, 0, 0);
        }
        if (count < 0)
            throw new InvalidOperationException("Terrain3D.TrySampleSplat failed.");
        if (count > MaxLayers)
            throw new InvalidOperationException(
                $"Terrain3D.TrySampleSplat returned {count} weights, exceeds maximum of {MaxLayers}."
            );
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
                int written = NativeMethods.acacia_terrain3d_sample_splat(
                    Entity,
                    worldPosition.X,
                    worldPosition.Z,
                    (nint)ptr,
                    count
                );
                if (written < 0)
                    throw new InvalidOperationException("Terrain3D.TrySampleSplat failed.");
                if (written != count)
                    throw new InvalidOperationException(
                        $"Terrain3D.TrySampleSplat wrote {written} weights, expected {count}."
                    );
            }
        }
        ValidateSplatWeights(weights);
        return true;
    }

    /// <summary>
    /// Check whether a world-space XZ position falls on a terrain
    /// hole. Throws where there is no terrain or its tile has not been
    /// streamed in yet; use <see cref="TryIsHole"/> for the non-throwing
    /// probe.
    /// </summary>
    public bool IsHole(Vector3 worldPosition)
    {
        if (!TryIsHole(worldPosition, out bool hole))
            throw new InvalidOperationException("Terrain3D.IsHole failed: no terrain at the requested position.");
        return hole;
    }

    /// <summary>
    /// Try to check whether a world-space XZ position falls on a terrain
    /// hole. Returns <c>false</c> where there is no terrain or its tile has
    /// not been streamed in yet.
    /// </summary>
    public bool TryIsHole(Vector3 worldPosition, out bool hole)
    {
        ValidateQueryPosition(worldPosition);
        EnsureAttached();
        int result = NativeMethods.acacia_terrain3d_is_hole(Entity, worldPosition.X, worldPosition.Z);
        hole = result == 1;
        return result switch
        {
            0 or 1 => true,
            2 => false,
            _ => throw new InvalidOperationException("Terrain3D.TryIsHole failed."),
        };
    }

    /// <summary>
    /// Raycast against the terrain heightmap, on the CPU and apart from
    /// physics. Returns whether the ray meets the terrain within
    /// <paramref name="maxDistance"/>, and where in <paramref name="hit"/>.
    /// <paramref name="direction"/> needs no unit length.
    /// </summary>
    public unsafe bool Raycast(Vector3 origin, Vector3 direction, float maxDistance, out TerrainHit hit)
    {
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        RuntimeReferenceGuards.RequireNonZero(direction, nameof(direction));
        RuntimeReferenceGuards.RequirePositive(maxDistance, nameof(maxDistance));
        EnsureAttached();

        Vector3 point = default;
        Vector3 normal = default;
        float distance = 0f;
        // One heightmap vertex a step misses no feature of the surface.
        float stepSize = TileWorldSize / (float)(HeightmapResolution - 1);
        int result = NativeMethods.acacia_terrain3d_raycast(
            Entity,
            origin.X,
            origin.Y,
            origin.Z,
            direction.X,
            direction.Y,
            direction.Z,
            maxDistance,
            stepSize,
            (nint)(&point.X),
            (nint)(&point.Y),
            (nint)(&point.Z),
            (nint)(&normal.X),
            (nint)(&normal.Y),
            (nint)(&normal.Z),
            (nint)(&distance)
        );
        hit = default;
        if (result == 0)
            return false;
        if (result != 1)
            throw new InvalidOperationException("Terrain3D.Raycast failed.");

        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        RequireTerrainNormal(normal, nameof(normal));
        RequireTerrainHeight(point.Y, nameof(point));
        RuntimeReferenceGuards.RequireNonNegative(distance, nameof(distance));
        if (distance > maxDistance)
            throw new InvalidOperationException("Terrain3D.Raycast returned a hit beyond maxDistance.");
        hit = new TerrainHit(point, normal, distance);
        return true;
    }

    internal void EnsureAttached() => EntityGuards.EnsureAlive(Entity);

    private static void ValidateQueryPosition(Vector3 worldPosition) =>
        RuntimeReferenceGuards.RequireFinite(worldPosition, nameof(worldPosition));

    private float RequireTerrainHeight(float height, string name)
    {
        RuntimeReferenceGuards.RequireFinite(height, name);
        var (min, max) = ReadHeightRange();
        if (height < min || height > max)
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
                throw new InvalidOperationException($"Terrain3D.TrySampleSplat returned invalid weight at index {i}.");
        }
    }

    private static void ThrowIfTerrainFailed(StatusCode status, string method)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Terrain3D.{method} failed: {status}.");
    }

    // --- Terrain3D tile content API (FFI-backed) --------------------------
    //
    // Terrain STRUCTURE (grid size, tile size, height range,
    // formats) stays authored in the TerrainData asset. These methods let
    // a script supply tile CONTENT into that authored frame at run time.
    // A script-created tile is caller-owned: it becomes resident
    // immediately and the camera-distance streaming + GPU memory-budget
    // systems never evict it. The only exit is ReleaseTile.

    /// <summary>
    /// Create a script-owned tile at grid cell <c>(x, y)</c>, filling it
    /// with the caller-supplied content. The cell must currently be empty
    /// and must not be listed by the loaded <see cref="TerrainDataAsset"/>;
    /// the new tile becomes immediately resident
    /// (<see cref="TerrainTileState.Active"/>) regardless of camera
    /// distance.
    ///
    /// Script-created tiles are never evicted by streaming (distance or
    /// memory budget) and reimporting or reloading the terrain asset does
    /// not remove them; only <see cref="ReleaseTile"/> removes them. If a
    /// reloaded terrain asset later lists a cell that a script already
    /// filled, the script's tile stays until released and logs one warning.
    /// </summary>
    /// <exception cref="TerrainTileException">
    /// The cell is already occupied or listed by the terrain asset (no
    /// silent overwrite), or the FFI rejected the request.
    /// </exception>
    public void CreateTile(int x, int y, in TerrainTileContent data)
    {
        WriteTile(x, y, in data, isCreate: true, nameof(CreateTile));
    }

    /// <summary>
    /// Replace the entire content of an already-resident tile at
    /// <c>(x, y)</c>. The tile must be resident
    /// (<see cref="TerrainTileState.Loaded"/> or
    /// <see cref="TerrainTileState.Active"/>).
    ///
    /// On a cell listed by the loaded <see cref="TerrainDataAsset"/>, this
    /// changes the running copy on this terrain node only; the tile asset on
    /// disk and shared asset cache are untouched, and streaming still owns
    /// the tile's residency.
    /// </summary>
    /// <exception cref="TerrainTileException">
    /// The tile is not resident, or the FFI rejected the request.
    /// </exception>
    public void UpdateTile(int x, int y, in TerrainTileContent data)
    {
        WriteTile(x, y, in data, isCreate: false, nameof(UpdateTile));
    }

    /// <summary>
    /// Write a sub-rectangle of world-space heights into a resident
    /// tile's heightmap. <paramref name="heights"/> is row-major and
    /// must have length <c>region.Width * region.Height</c>.
    /// </summary>
    internal void WriteHeights(int x, int y, in TexelRect region, ReadOnlySpan<float> heights)
    {
        RequireNonNegativeTileCoord(x, y, nameof(WriteHeights));
        RequireRegionShape(in region, nameof(WriteHeights));
        long area = (long)region.Width * region.Height;
        if (heights.Length != area)
            throw new ArgumentException(
                $"Terrain3D.WriteHeights expects {area} heights (region {region.Width}x{region.Height}), got "
                    + $"{heights.Length}.",
                nameof(heights)
            );
        ValidateFinite(heights, nameof(heights));
        ValidateAttachedTileCoord(x, y, nameof(WriteHeights));
        ValidateRegionInTile(in region, HeightmapResolution, nameof(WriteHeights));

        StatusCode status;
        unsafe
        {
            fixed (float* heightsPtr = heights)
            {
                status = NativeMethods.acacia_terrain3d_write_heights(
                    Entity,
                    (uint)x,
                    (uint)y,
                    (uint)region.X,
                    (uint)region.Y,
                    (uint)region.Width,
                    (uint)region.Height,
                    (nint)heightsPtr,
                    (uint)heights.Length
                );
            }
        }
        ThrowIfTileFailed(status, nameof(WriteHeights));
    }

    /// <summary>
    /// Read a sub-rectangle of a resident tile's heightmap into
    /// <paramref name="heights"/> as world-space values, row-major. The
    /// destination span must have length
    /// <c>region.Width * region.Height</c>.
    /// </summary>
    internal void ReadHeights(int x, int y, in TexelRect region, Span<float> heights)
    {
        RequireNonNegativeTileCoord(x, y, nameof(ReadHeights));
        RequireRegionShape(in region, nameof(ReadHeights));
        long area = (long)region.Width * region.Height;
        if (heights.Length != area)
            throw new ArgumentException(
                $"Terrain3D.ReadHeights expects a destination of {area} elements (region {region.Width}x{region.Height}"
                    + $"), got {heights.Length}.",
                nameof(heights)
            );
        ValidateAttachedTileCoord(x, y, nameof(ReadHeights));
        ValidateRegionInTile(in region, HeightmapResolution, nameof(ReadHeights));

        StatusCode status;
        unsafe
        {
            fixed (float* heightsPtr = heights)
            {
                status = NativeMethods.acacia_terrain3d_read_heights(
                    Entity,
                    (uint)x,
                    (uint)y,
                    (uint)region.X,
                    (uint)region.Y,
                    (uint)region.Width,
                    (uint)region.Height,
                    (nint)heightsPtr,
                    (uint)heights.Length
                );
            }
        }
        ThrowIfTileFailed(status, nameof(ReadHeights));
    }

    /// <summary>
    /// Evict a script-created tile at <c>(x, y)</c>: drop its CPU data,
    /// release its GPU slot, and remove its collider. The tile
    /// transitions to <see cref="TerrainTileState.Unloaded"/>. This is
    /// the only exit for script-created tiles; streamed tiles are
    /// managed by the camera-distance system and cannot be released.
    /// </summary>
    /// <exception cref="TerrainTileException">
    /// There is no script-created tile at the cell, or the FFI rejected
    /// the request.
    /// </exception>
    public void ReleaseTile(int x, int y)
    {
        RequireNonNegativeTileCoord(x, y, nameof(ReleaseTile));
        ValidateAttachedTileCoord(x, y, nameof(ReleaseTile));
        StatusCode status = NativeMethods.acacia_terrain3d_release_tile(Entity, (uint)x, (uint)y);
        ThrowIfTileFailed(status, nameof(ReleaseTile));
    }

    /// <summary>
    /// Query the streaming state of the tile at grid cell <c>(x, y)</c>.
    /// A cell with no spawned tile reports
    /// <see cref="TerrainTileState.Unloaded"/>.
    /// </summary>
    internal TerrainTileState GetTileState(int x, int y)
    {
        RequireNonNegativeTileCoord(x, y, nameof(GetTileState));
        ValidateAttachedTileCoord(x, y, nameof(GetTileState));
        uint raw;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain3d_get_tile_state(Entity, (uint)x, (uint)y, (nint)(&raw));
        }
        ThrowIfTileFailed(status, nameof(GetTileState));
        return raw switch
        {
            0 => TerrainTileState.Unloaded,
            1 => TerrainTileState.Loading,
            2 => TerrainTileState.Loaded,
            3 => TerrainTileState.Active,
            _ => throw new InvalidOperationException($"Terrain3D.GetTileState returned an unknown state code {raw}."),
        };
    }

    private void WriteTile(int x, int y, in TerrainTileContent data, bool isCreate, string method)
    {
        RequireNonNegativeTileCoord(x, y, method);
        ValidateFinite(data.Heights, $"{nameof(data)}.Heights");
        ValidateAttachedTileCoord(x, y, method);
        var (resolution, splatResolution) = ReadResolutions();
        ValidateTileContent(in data, resolution, splatResolution, method);

        byte[] holeFlags = HoleFlags(data.Holes);
        StatusCode status;
        unsafe
        {
            fixed (float* heightsPtr = data.Heights)
            fixed (byte* splatsPtr = data.Splats)
            fixed (byte* holesPtr = holeFlags)
            {
                if (isCreate)
                {
                    status = NativeMethods.acacia_terrain3d_create_tile(
                        Entity,
                        (uint)x,
                        (uint)y,
                        (nint)heightsPtr,
                        (uint)data.Heights.Length,
                        (nint)splatsPtr,
                        (uint)data.Splats.Length,
                        (nint)holesPtr,
                        (uint)holeFlags.Length
                    );
                }
                else
                {
                    status = NativeMethods.acacia_terrain3d_update_tile(
                        Entity,
                        (uint)x,
                        (uint)y,
                        (nint)heightsPtr,
                        (uint)data.Heights.Length,
                        (nint)splatsPtr,
                        (uint)data.Splats.Length,
                        (nint)holesPtr,
                        (uint)holeFlags.Length
                    );
                }
            }
        }
        ThrowIfTileFailed(status, method);
    }

    /// <summary>
    /// The hole flags as the C ABI takes them: one byte a texel, 1 for a hole and 0 for ground,
    /// whatever bits a <see cref="bool"/> of <paramref name="holes"/> holds.
    /// </summary>
    internal static byte[] HoleFlags(ReadOnlySpan<bool> holes)
    {
        if (holes.IsEmpty)
            return [];
        ReadOnlySpan<byte> bits = MemoryMarshal.AsBytes(holes);
        byte[] flags = new byte[bits.Length];
        for (int i = 0; i < bits.Length; i++)
            flags[i] = bits[i] != 0 ? (byte)1 : (byte)0;
        return flags;
    }

    // Checks that need no terrain run before the entity guard; checks
    // against the native grid and resolutions run after it, through the
    // static validators below.

    private static void RequireNonNegativeTileCoord(int x, int y, string method)
    {
        if (x < 0 || y < 0)
            throw new ArgumentOutOfRangeException(
                nameof(x),
                $"Terrain3D.{method} tile coordinate must be non-negative; got ({x}, {y})."
            );
    }

    private void ValidateAttachedTileCoord(int x, int y, string method)
    {
        var (gridWidth, gridHeight) = ReadGridSize();
        ValidateTileInGrid(x, y, gridWidth, gridHeight, method);
    }

    internal static void ValidateTileInGrid(int x, int y, int gridWidth, int gridHeight, string method)
    {
        RequireNonNegativeTileCoord(x, y, method);
        if (x >= gridWidth || y >= gridHeight)
            throw new ArgumentOutOfRangeException(
                nameof(x),
                $"Terrain3D.{method} tile coordinate ({x}, {y}) is outside the {gridWidth}x{gridHeight} grid."
            );
    }

    private static void RequireRegionShape(in TexelRect region, string method)
    {
        if (region.X < 0 || region.Y < 0 || region.Width <= 0 || region.Height <= 0)
            throw new ArgumentOutOfRangeException(
                nameof(region),
                $"Terrain3D.{method} region must have non-negative origin and positive size; got {region}."
            );
    }

    internal static void ValidateRegionInTile(in TexelRect region, int resolution, string method)
    {
        RequireRegionShape(in region, method);
        long xEnd = (long)region.X + region.Width;
        long yEnd = (long)region.Y + region.Height;
        if (xEnd > resolution || yEnd > resolution)
            throw new ArgumentOutOfRangeException(
                nameof(region),
                $"Terrain3D.{method} region {region} exceeds the {resolution}x{resolution} tile resolution."
            );
    }

    internal static void ValidateTileContent(
        in TerrainTileContent data,
        int resolution,
        int splatResolution,
        string method
    )
    {
        long texels = (long)resolution * resolution;
        if (data.Heights.Length != texels)
            throw new ArgumentException(
                $"Terrain3D.{method} requires {texels} heights ({resolution}x{resolution}), got {data.Heights.Length}.",
                nameof(data)
            );

        // Optional splat channel: empty, or exactly one RGBA8 splatmap
        // at the splat resolution.
        long expectedSplats = (long)splatResolution * splatResolution * 4;
        if (!data.Splats.IsEmpty && data.Splats.Length != expectedSplats)
            throw new ArgumentException(
                $"Terrain3D.{method} splats must be empty or one RGBA8 splatmap of {expectedSplats} bytes "
                    + $"({splatResolution}x{splatResolution}x4), got {data.Splats.Length}.",
                nameof(data)
            );

        // Optional hole channel: empty, or resolution^2 bools.
        if (!data.Holes.IsEmpty && data.Holes.Length != texels)
            throw new ArgumentException(
                $"Terrain3D.{method} holes must be empty or {texels} flags ({resolution}x{resolution}), got "
                    + $"{data.Holes.Length}.",
                nameof(data)
            );
    }

    private static void ValidateFinite(ReadOnlySpan<float> values, string name)
    {
        for (int i = 0; i < values.Length; i++)
        {
            if (!float.IsFinite(values[i]))
                throw new ArgumentException($"{name} contains a non-finite value at index {i}.", name);
        }
    }

    private static void ThrowIfTileFailed(StatusCode status, string method) =>
        TerrainTileException.ThrowIfFailed(status, $"Terrain3D.{method} failed");

    private static void ThrowIfContentFailed(StatusCode status, string method)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe($"Terrain3D.{method} failed", status));
    }
}
