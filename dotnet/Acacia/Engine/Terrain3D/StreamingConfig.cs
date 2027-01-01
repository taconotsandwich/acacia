#nullable enable

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// Streaming configuration for a single <see cref="Terrain3D"/>.
/// Distances are in world-space metres; the memory budget is in
/// megabytes. What is left unset has its default.
/// </summary>
public readonly struct StreamingConfig : IEquatable<StreamingConfig>
{
    private readonly float? _loadDistance;
    private readonly float? _hysteresisMargin;
    private readonly int? _memoryBudgetMb;
    private readonly int? _maxConcurrentLoads;
    private readonly bool _singleMip;

    /// <summary>
    /// Distance inside which a tile that is not resident begins loading.
    /// Defaults to <c>1000.0</c>.
    /// </summary>
    public float LoadDistance
    {
        get => _loadDistance ?? 1_000f;
        init => _loadDistance = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
    }

    /// <summary>
    /// Extra distance past <see cref="LoadDistance"/> a tile must
    /// travel before it unloads, which keeps it from loading and unloading
    /// in turns while the camera sits on the boundary. Defaults to
    /// <c>128.0</c>.
    /// </summary>
    public float HysteresisMargin
    {
        get => _hysteresisMargin ?? 128f;
        init => _hysteresisMargin = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
    }

    /// <summary>
    /// Soft GPU memory budget in megabytes. The streaming system
    /// evicts the most distant tiles when the resident ones would exceed
    /// it; <c>0</c> sets no budget. Defaults to <c>512</c>.
    /// </summary>
    public int MemoryBudgetMb
    {
        get => _memoryBudgetMb ?? 512;
        init
        {
            ArgumentOutOfRangeException.ThrowIfNegative(value);
            _memoryBudgetMb = value;
        }
    }

    /// <summary>
    /// The most tiles that load at the same time, at least <c>1</c>;
    /// further ones wait until a slot frees up. Defaults to <c>4</c>.
    /// </summary>
    public int MaxConcurrentLoads
    {
        get => _maxConcurrentLoads ?? 4;
        init
        {
            ArgumentOutOfRangeException.ThrowIfLessThan(value, 1);
            _maxConcurrentLoads = value;
        }
    }

    /// <summary>
    /// Whether a distant tile uploads a coarser heightmap mip first and
    /// refines it as the camera approaches, as it does unless set. When
    /// <c>false</c>, every tile uploads its full heightmap.
    /// </summary>
    public bool MipStreaming
    {
        get => !_singleMip;
        init => _singleMip = !value;
    }

    /// <summary>
    /// Distance at which a resident tile unloads:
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

    public bool Equals(StreamingConfig other) =>
        LoadDistance.Equals(other.LoadDistance)
        && HysteresisMargin.Equals(other.HysteresisMargin)
        && MemoryBudgetMb == other.MemoryBudgetMb
        && MaxConcurrentLoads == other.MaxConcurrentLoads
        && MipStreaming == other.MipStreaming;

    public override bool Equals(object? obj) => obj is StreamingConfig other && Equals(other);

    public override int GetHashCode() =>
        HashCode.Combine(LoadDistance, HysteresisMargin, MemoryBudgetMb, MaxConcurrentLoads, MipStreaming);

    public static bool operator ==(StreamingConfig left, StreamingConfig right) => left.Equals(right);

    public static bool operator !=(StreamingConfig left, StreamingConfig right) => !left.Equals(right);
}
