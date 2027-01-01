#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Counters returned by <see cref="TiledNavMesh.TickStreaming"/>. Mirrors
/// <c>acacia_navigation3d::StreamingTickResult</c>.
/// </summary>
internal readonly struct StreamingTickResult
{
    public int Loaded { get; }
    public int Unloaded { get; }
    public int Pending { get; }
    public int Failed { get; }
    public int ExcessInRange { get; }

    public StreamingTickResult(int loaded, int unloaded, int pending, int failed, int excessInRange)
    {
        Loaded = loaded;
        Unloaded = unloaded;
        Pending = pending;
        Failed = failed;
        ExcessInRange = excessInRange;
    }

    public bool IsSteadyState => Loaded == 0 && Unloaded == 0 && Pending == 0 && Failed == 0 && ExcessInRange == 0;
}
