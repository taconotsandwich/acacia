#nullable enable

namespace Acacia.Engine.Zones;

public sealed class ZoneQuery : IDisposable
{
    public ZoneDimension Dimension { get; }
    public ZoneQuery2D? Query2D { get; }
    public ZoneQuery3D? Query3D { get; }

    public ZoneQuery(ZoneQuery2D query)
    {
        Query2D = query ?? throw new ArgumentNullException(nameof(query));
        Dimension = ZoneDimension.TwoD;
    }

    public ZoneQuery(ZoneQuery3D query)
    {
        Query3D = query ?? throw new ArgumentNullException(nameof(query));
        Dimension = ZoneDimension.ThreeD;
    }

    internal void EnsureLive()
    {
        if (Query2D is { } q2d)
            q2d.RequireLive();
        else
            Query3D!.RequireLive();
    }

    /// <summary>
    /// Copy the zones covering the query's point into
    /// <paramref name="destination"/>, in the order resolution applies them.
    /// </summary>
    /// <returns>
    /// How many zones cover the point. When that is more than the span
    /// holds, only the first ones were copied.
    /// </returns>
    public int Hits(Span<ZoneHit> destination) =>
        Dimension == ZoneDimension.TwoD ? Query2D!.Hits(destination) : Query3D!.Hits(destination);

    /// <summary>
    /// Clear <paramref name="destination"/> and fill it with the zones
    /// covering the query's point, in the order resolution applies them.
    /// </summary>
    /// <returns>How many zones cover the point, the list's new length.</returns>
    public int Hits(List<ZoneHit> destination) =>
        Dimension == ZoneDimension.TwoD ? Query2D!.Hits(destination) : Query3D!.Hits(destination);

    public IReadOnlyList<ZoneContribution<T>> Contributions<T>(ZoneType<T> type, Func<T, bool>? eligibility = null) =>
        Dimension == ZoneDimension.TwoD
            ? Query2D!.Contributions(type, eligibility)
            : Query3D!.Contributions(type, eligibility);

    public T Resolve<T>(ZoneType<T> type, T @base, Func<T, bool>? eligibility = null) =>
        Dimension == ZoneDimension.TwoD
            ? Query2D!.Resolve(type, @base, eligibility)
            : Query3D!.Resolve(type, @base, eligibility);

    public void Dispose()
    {
        Query2D?.Dispose();
        Query3D?.Dispose();
    }
}
