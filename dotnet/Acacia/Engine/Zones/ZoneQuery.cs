#nullable enable

namespace Acacia.Engine.Zones;

/// <summary>
/// The zones that cover one point, as of the moment of the query: a
/// <see cref="ZoneQuery2D"/> or a <see cref="ZoneQuery3D"/>.
/// </summary>
public abstract class ZoneQuery : IDisposable
{
    private readonly ZoneQueryBuffer? _leasedBuffer;
    private ulong _handle;

    private protected ZoneQuery(ulong handle, ZoneQueryBuffer? leasedBuffer)
    {
        _handle = handle;
        _leasedBuffer = leasedBuffer;
    }

    /// <summary>The revision of the zones the query saw.</summary>
    public ulong SnapshotRevision
    {
        get
        {
            RequireLive();
            return QueriedRevision;
        }
    }

    /// <summary>The zone layers the query looked at.</summary>
    public ZoneLayerMask Layers
    {
        get
        {
            RequireLive();
            return QueriedLayers;
        }
    }

    private protected abstract ulong QueriedRevision { get; }

    private protected abstract ZoneLayerMask QueriedLayers { get; }

    private protected abstract ZoneQueryWire.HitsCall HitsCall { get; }

    private protected abstract ZoneQueryWire.ContributionsCall ContributionsCall { get; }

    private protected abstract ZoneQueryWire.ResolveCall ResolveCall { get; }

    private protected abstract StatusCode Release(ulong handle);

    /// <summary>
    /// Copy the zones covering the query's point into
    /// <paramref name="destination"/>, in the order resolution applies them:
    /// ascending priority, a global zone before a bounded one at a tie.
    /// </summary>
    /// <returns>
    /// How many zones cover the point. When that is more than the span
    /// holds, only the first ones were copied.
    /// </returns>
    public int Hits(Span<ZoneHit> destination) => ZoneQueryWire.Hits(RequireLive(), destination, HitsCall);

    /// <summary>
    /// Clear <paramref name="destination"/> and fill it with the zones
    /// covering the query's point, in the order resolution applies them.
    /// </summary>
    /// <returns>How many zones cover the point, the list's new length.</returns>
    public int Hits(List<ZoneHit> destination) => ZoneQueryWire.Hits(RequireLive(), destination, HitsCall);

    public IReadOnlyList<ZoneContribution<T>> Contributions<T>(ZoneType<T> type, Func<T, bool>? eligibility = null) =>
        ZoneQueryWire.Contributions(RequireLive(), type, eligibility, ContributionsCall);

    public T Resolve<T>(ZoneType<T> type, T @base, Func<T, bool>? eligibility = null) =>
        ZoneQueryWire.Resolve(RequireLive(), type, @base, eligibility, ContributionsCall, ResolveCall);

    internal ulong RequireLive() =>
        _handle != 0 ? _handle : throw new ZoneException(ZoneErrorCode.StaleHandle, "The zone query was disposed.");

    public void Dispose()
    {
        ulong handle = _handle;
        if (handle == 0)
            return;
        _handle = 0;
        try
        {
            ZoneNative.Check(Release(handle));
        }
        finally
        {
            _leasedBuffer?.EndLease();
        }
    }
}
