#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Exponential-backoff retry behaviour applied to transient
/// <see cref="TileSource"/> failures. Mirrors
/// <c>acacia_navigation3d::TileRetryPolicy</c>.
/// </summary>
public readonly struct TileRetryPolicy
{
    public uint MaxRetries { get; }
    public uint InitialBackoffMs { get; }
    public float BackoffMultiplier { get; }
    public uint MaxBackoffMs { get; }

    public TileRetryPolicy(
        uint maxRetries,
        uint initialBackoffMs,
        float backoffMultiplier,
        uint maxBackoffMs)
    {
        MaxRetries = maxRetries;
        InitialBackoffMs = initialBackoffMs;
        BackoffMultiplier = backoffMultiplier;
        MaxBackoffMs = maxBackoffMs;
    }

    public static TileRetryPolicy Default => new(0u, 100u, 2.0f, 5000u);
}
