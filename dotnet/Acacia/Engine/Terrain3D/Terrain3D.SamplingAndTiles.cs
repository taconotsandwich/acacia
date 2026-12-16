// C# wrapper for the Rust `acacia_terrain::Terrain3D` ECS component.
//
// Exposes the terrain root
// component to scripts: read-only configuration (read through the FFI
// from the component and its loaded `TerrainData` asset) plus the CPU-side sampling
// queries (`SampleHeight`, `SampleNormal`, `SampleSplat`, `IsHole`,
// `Raycast`) wired to the generated Rust FFI exports.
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

namespace Acacia.Engine.Terrain3D;

public sealed partial class Terrain3D
{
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
            count = NativeMethods.acacia_terrain3d_sample_splat(Entity.Inner, worldPosition.X, worldPosition.Z, 0, 0);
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
                    Entity.Inner,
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
    /// hole. Returns <c>false</c> for solid terrain and throws for
    /// native error states.
    /// </summary>
    public bool IsHole(Vector3 worldPosition)
    {
        ValidateQueryPosition(worldPosition);
        EnsureAttached();
        int result = NativeMethods.acacia_terrain3d_is_hole(Entity.Inner, worldPosition.X, worldPosition.Z);
        return result switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException("Terrain3D.IsHole failed."),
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
        out Vector3 hitNormal
    )
    {
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        RuntimeReferenceGuards.RequireNonZero(direction, nameof(direction));
        RuntimeReferenceGuards.RequirePositive(maxDistance, nameof(maxDistance));
        EnsureAttached();

        float hx = 0.0f,
            hy = 0.0f,
            hz = 0.0f;
        float nx = 0.0f,
            ny = 1.0f,
            nz = 0.0f;
        float dist = 0.0f;
        // Default `step_size` to the per-vertex spacing
        // suggestion (`tile_world_size / heightmap_resolution`).
        // For a 256m tile at 1025 verts that's ~0.25m — fine for
        // character physics; AI / long-range queries may want a
        // larger value via a direct FFI call.
        float stepSize = TileWorldSize / (float)(HeightmapResolution - 1);
        int result = NativeMethods.acacia_terrain3d_raycast(
            Entity.Inner,
            origin.X,
            origin.Y,
            origin.Z,
            direction.X,
            direction.Y,
            direction.Z,
            maxDistance,
            stepSize,
            (nint)(&hx),
            (nint)(&hy),
            (nint)(&hz),
            (nint)(&nx),
            (nint)(&ny),
            (nint)(&nz),
            (nint)(&dist)
        );
        if (result == 0)
        {
            hitPoint = default;
            hitNormal = default;
            return false;
        }
        if (result != 1)
            throw new InvalidOperationException("Terrain3D.Raycast failed.");

        hitPoint = new Vector3(hx, hy, hz);
        hitNormal = new Vector3(nx, ny, nz);
        RuntimeReferenceGuards.RequireFinite(hitPoint, nameof(hitPoint));
        RequireTerrainNormal(hitNormal, nameof(hitNormal));
        RequireTerrainHeight(hitPoint.Y, nameof(hitPoint));
        RuntimeReferenceGuards.RequireNonNegative(dist, nameof(dist));
        if (dist > maxDistance)
            throw new InvalidOperationException("Terrain3D.Raycast returned a hit beyond maxDistance.");
        return true;
    }

    internal void EnsureAttached() => EntityGuards.EnsureAlive(Entity.Inner);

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
                    Entity.Inner,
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
        ThrowIfContentFailed(status, nameof(WriteHeights));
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
                    Entity.Inner,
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
        RequireNonNegativeTileCoord(x, y, nameof(ReleaseTile));
        ValidateAttachedTileCoord(x, y, nameof(ReleaseTile));
        StatusCode status = NativeMethods.acacia_terrain3d_release_tile(Entity.Inner, (uint)x, (uint)y);
        ThrowIfContentFailed(status, nameof(ReleaseTile));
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
            status = NativeMethods.acacia_terrain3d_get_tile_state(Entity.Inner, (uint)x, (uint)y, (nint)(&raw));
        }
        ThrowIfContentFailed(status, nameof(GetTileState));
        return raw switch
        {
            0 => TerrainTileState.Unloaded,
            1 => TerrainTileState.Loading,
            2 => TerrainTileState.Loaded,
            3 => TerrainTileState.Active,
            _ => throw new InvalidOperationException($"Terrain3D.GetTileState returned an unknown state code {raw}."),
        };
    }

    private void WriteTile(int x, int y, in TerrainTileData data, bool isCreate, string method)
    {
        RequireNonNegativeTileCoord(x, y, method);
        ValidateFinite(data.Heights, $"{nameof(data)}.Heights");
        ValidateAttachedTileCoord(x, y, method);
        var (resolution, splatResolution) = ReadResolutions();
        ValidateTileContent(in data, resolution, splatResolution, method);

        StatusCode status;
        unsafe
        {
            fixed (float* heightsPtr = data.Heights)
            fixed (byte* splatsPtr = data.Splats)
            fixed (bool* holesPtr = data.Holes)
            {
                if (isCreate)
                {
                    status = NativeMethods.acacia_terrain3d_create_tile(
                        Entity.Inner,
                        (uint)x,
                        (uint)y,
                        (nint)heightsPtr,
                        (uint)data.Heights.Length,
                        (nint)splatsPtr,
                        (uint)data.Splats.Length,
                        (nint)holesPtr,
                        (uint)data.Holes.Length
                    );
                }
                else
                {
                    status = NativeMethods.acacia_terrain3d_update_tile(
                        Entity.Inner,
                        (uint)x,
                        (uint)y,
                        (nint)heightsPtr,
                        (uint)data.Heights.Length,
                        (nint)splatsPtr,
                        (uint)data.Splats.Length,
                        (nint)holesPtr,
                        (uint)data.Holes.Length
                    );
                }
            }
        }
        ThrowIfContentFailed(status, method);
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
        in TerrainTileData data,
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

    private static void ThrowIfContentFailed(StatusCode status, string method)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe($"Terrain3D.{method} failed", status));
    }
}
