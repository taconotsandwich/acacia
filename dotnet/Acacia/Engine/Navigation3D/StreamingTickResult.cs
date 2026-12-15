#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Counters returned by <see cref="TiledNavMesh.TickStreaming"/>. Mirrors
/// <c>acacia_navigation3d::StreamingTickResult</c>.
/// </summary>
public readonly struct StreamingTickResult
{
    public uint Loaded { get; }
    public uint Unloaded { get; }
    public uint Pending { get; }
    public uint Failed { get; }
    public uint ExcessInRange { get; }

    public StreamingTickResult(
        uint loaded,
        uint unloaded,
        uint pending,
        uint failed,
        uint excessInRange)
    {
        Loaded = loaded;
        Unloaded = unloaded;
        Pending = pending;
        Failed = failed;
        ExcessInRange = excessInRange;
    }

    public bool IsSteadyState =>
        Loaded == 0 && Unloaded == 0 && Pending == 0 && Failed == 0 && ExcessInRange == 0;
}
