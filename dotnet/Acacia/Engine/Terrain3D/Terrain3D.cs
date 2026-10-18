// C# wrapper for the Rust `acacia_terrain::Terrain3D` ECS component.
//
// Spec the design notes §12 "C# API". Exposes the terrain root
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

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// Root terrain component. Spec §12 "Terrain3D Component Wrapper".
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
    /// channel. <see cref="TerrainEditor.Paint"/> rejects out-of-range
    /// indices up front so a multi-layer paint loop cannot silently
    /// no-op against a non-existent layer.
    /// </summary>
    public const int MaxLayers = 16;

    private float _friction = 1.0f;
    private float _restitution;
    private uint _collisionGroupMembership = 0xFFFFFFFFu;
    private uint _collisionGroupFilter = 0xFFFFFFFFu;

    internal Terrain3D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>Return the entity's native Terrain3D wrapper, throwing if absent.</summary>
    public static Terrain3D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<Terrain3D>(entity.Inner, out var terrain)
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
            float size = NativeMethods.acacia_terrain_get_tile_world_size(Entity.Inner);
            if (!float.IsFinite(size) || size <= 0.0f)
                throw new InvalidOperationException("Terrain3D.TileWorldSize failed: the entity has no Terrain3D component.");
            return size;
        }
    }

    /// <summary>Lower bound of the loaded <see cref="TerrainData"/> height range.</summary>
    public float MinHeight => ReadHeightRange().Min;

    /// <summary>Upper bound of the loaded <see cref="TerrainData"/> height range.</summary>
    public float MaxHeight => ReadHeightRange().Max;

    /// <summary>Texels per tile edge in the loaded <see cref="TerrainData"/> heightmaps.</summary>
    public int HeightmapResolution => ReadResolutions().Heightmap;

    /// <summary>Texels per tile edge in the loaded <see cref="TerrainData"/> splatmaps.</summary>
    public int SplatmapResolution => ReadResolutions().Splatmap;

    /// <summary>Number of material layers on the loaded <see cref="TerrainData"/>.</summary>
    public int LayerCount
    {
        get
        {
            EnsureAttached();
            int count = NativeMethods.acacia_terrain_get_layer_count(Entity.Inner);
            if (count < 0)
                throw new InvalidOperationException("Terrain3D.LayerCount failed: the entity has no Terrain3D component or its TerrainData is not loaded.");
            return count;
        }
    }

    private (int Width, int Height) ReadGridSize()
    {
        EnsureAttached();
        uint width = 0, height = 0;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain_get_grid_size(
                Entity.Inner, (nint)(&width), (nint)(&height));
        }
        ThrowIfContentFailed(status, "GridSize");
        return (checked((int)width), checked((int)height));
    }

    private (float Min, float Max) ReadHeightRange()
    {
        EnsureAttached();
        float min = 0.0f, max = 0.0f;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain_get_height_range(
                Entity.Inner, (nint)(&min), (nint)(&max));
        }
        ThrowIfContentFailed(status, "HeightRange");
        return (min, max);
    }

    private (int Heightmap, int Splatmap) ReadResolutions()
    {
        EnsureAttached();
        uint heightmap = 0, splatmap = 0;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain_get_resolutions(
                Entity.Inner, (nint)(&heightmap), (nint)(&splatmap));
        }
        ThrowIfContentFailed(status, "Resolutions");
        return (checked((int)heightmap), checked((int)splatmap));
    }

    // The clipmap, collision and streaming settings below read and write
    // the native component, so they always match what the renderer, the
    // physics sync and the streaming system use.

    /// <summary>
    /// Number of clipmap LOD rings. Spec default: 6. Higher values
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
    /// Spec default: 64. A write takes effect on the next rendered
    /// frame.
    /// </summary>
    public int ClipmapBaseResolution
    {
        get => checked((int)ReadSettings().ClipmapBaseResolution);
        set
        {
            if (value < 2 || value > 1024)
                throw new ArgumentOutOfRangeException(nameof(value), value, "ClipmapBaseResolution must be in [2, 1024].");
            var settings = ReadSettings();
            settings.ClipmapBaseResolution = (uint)value;
            WriteSettings(settings);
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
    /// <c>internal</c> so the world loader / engine plumbing can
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
                MemoryBudgetMb = settings.MemoryBudgetMb,
                MaxConcurrentLoads = settings.MaxConcurrentLoads,
                MipStreaming = settings.MipStreaming != 0,
            };
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            value.Validate();
            var settings = ReadSettings();
            settings.LoadDistance = value.LoadDistance;
            settings.HysteresisMargin = value.HysteresisMargin;
            settings.MemoryBudgetMb = value.MemoryBudgetMb;
            settings.MaxConcurrentLoads = value.MaxConcurrentLoads;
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
            status = NativeMethods.acacia_terrain_get_settings(Entity.Inner, (nint)(&settings));
        }
        ThrowIfContentFailed(status, "Settings");
        return settings;
    }

    private void WriteSettings(FfiTerrainSettings settings)
    {
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_terrain_set_settings(Entity.Inner, (nint)(&settings));
        }
        ThrowIfContentFailed(status, "Settings");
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
            throw new InvalidOperationException("Terrain3D.SampleHeight failed: no terrain height at the requested position.");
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
            status = NativeMethods.acacia_terrain_try_sample_height(
                Entity.Inner, worldPosition.X, worldPosition.Z, (nint)(&sampled));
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
            throw new InvalidOperationException("Terrain3D.SampleNormal failed: no terrain height at the requested position.");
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
            throw new InvalidOperationException("Terrain3D.SampleSplat failed: no terrain height at the requested position.");
        return weights;
    }
}

/// <summary>
/// Content for a single terrain tile supplied by a script through
/// <see cref="Terrain3D.CreateTile"/> / <see cref="Terrain3D.UpdateTile"/>.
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
/// <see cref="Terrain3D.WriteHeights"/> / <see cref="Terrain3D.ReadHeights"/>.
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
