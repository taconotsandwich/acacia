// C# wrapper for the Rust `acacia_terrain::StreamingConfig`.
//
// Spec the design notes §12 "C# API" and §6 "Streaming". This is a
// plain-old-data record carrying the load/unload distances and GPU
// memory budget the streaming system reads each frame. Mirrors the
// Rust struct field-for-field so a future FFI bindgen pass can
// generate the round-trip glue without touching the public surface.
//
// `StreamingConfig` is consumed by `Terrain3D.StreamingConfig` (see
// `Terrain3D.cs`). The runtime uses the Rust-side struct directly;
// this type exists to give scripts and the editor a CLR-native
// shape to read and write.
#nullable enable

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// Streaming configuration for a single <see cref="Terrain3D"/>.
/// Distances are in world-space metres; the memory budget is in
/// megabytes.
/// </summary>
public sealed record StreamingConfig
{
    private float _loadDistance = 1_000.0f;
    private float _hysteresisMargin = 128.0f;

    /// <summary>
    /// Distance inside which an <c>Unloaded</c> tile begins loading.
    /// Defaults to <c>1000.0</c> per spec §6 "Streaming Configuration".
    /// </summary>
    public float LoadDistance
    {
        get => _loadDistance;
        init => _loadDistance = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
    }

    /// <summary>
    /// Extra distance past <see cref="LoadDistance"/> a tile must
    /// travel before transitioning back to <c>Unloaded</c>. Drives
    /// the spec's hysteresis guarantee that prevents oscillation
    /// when the camera sits on the boundary. Defaults to
    /// <c>128.0</c>.
    /// </summary>
    public float HysteresisMargin
    {
        get => _hysteresisMargin;
        init => _hysteresisMargin = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
    }

    /// <summary>
    /// Soft GPU memory budget in megabytes. The streaming system
    /// evicts the most-distant <c>Active</c> tiles when total tile
    /// residency would exceed this limit. Setting to <c>0</c>
    /// disables the eviction path. Defaults to <c>512</c>.
    /// </summary>
    public uint MemoryBudgetMb { get; init; } = 512;

    /// <summary>
    /// Maximum number of tiles in the <c>Loading</c> state at any
    /// one time. Caps concurrent async tile loads issued each tick;
    /// further candidates wait (still <c>Unloaded</c>) until a slot
    /// frees up. Defaults to <c>4</c> per spec §6 "Streaming
    /// Configuration". Setting to <c>0</c> disables the throttle
    /// (unbounded concurrency).
    /// </summary>
    public uint MaxConcurrentLoads { get; init; } = 4;

    /// <summary>
    /// Toggle the per-tile mip-streaming policy. When <c>true</c>
    /// (the spec default) distant tiles upload a coarser heightmap
    /// mip first and refine to the base mip as the camera
    /// approaches — capping peak GPU memory and letting streaming
    /// finish sooner for far-away grid cells. When <c>false</c>,
    /// every tile uploads mip 0 only, matching the legacy
    /// single-mip behaviour for users who disabled mip generation
    /// in their asset pipeline.
    /// </summary>
    public bool MipStreaming { get; init; } = true;

    /// <summary>
    /// Distance at which a loaded tile transitions back to
    /// <c>Unloaded</c>. Always
    /// <c>LoadDistance + HysteresisMargin</c>.
    /// </summary>
    public float UnloadDistance
    {
        get
        {
            float unloadDistance = LoadDistance + HysteresisMargin;
            if (!float.IsFinite(unloadDistance))
                throw new InvalidOperationException("StreamingConfig unload distance must be finite.");
            return unloadDistance;
        }
    }

    /// <summary>The spec defaults (1 km / 128 m / 512 MB / 4 loads).</summary>
    public static StreamingConfig Default => new();

    internal void Validate()
    {
        _ = UnloadDistance;
    }
}
