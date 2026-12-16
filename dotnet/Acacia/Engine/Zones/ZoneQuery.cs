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
