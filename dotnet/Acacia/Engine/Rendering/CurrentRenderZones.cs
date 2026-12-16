#nullable enable

using Acacia.Engine.Zones;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Read-only view of the active render output's frozen zone query and
/// optional selected anchor during custom render execution.
/// </summary>
internal sealed class CurrentRenderZones : IDisposable
{
    private CurrentRenderZones(ZoneQuery query, EntityRef? anchor)
    {
        Query = query;
        Anchor = anchor;
    }

    public ZoneQuery Query { get; }

    public EntityRef? Anchor { get; }

    public static unsafe CurrentRenderZones? Current
    {
        get
        {
            byte hasZones = 0;
            byte dimension = 0;
            byte hasAnchor = 0;
            Entity anchor = default;
            ulong queryHandle = 0;
            StatusCode status = NativeMethods.acacia_render_zones_get(
                (IntPtr)(&hasZones),
                (IntPtr)(&dimension),
                (IntPtr)(&hasAnchor),
                (IntPtr)(&anchor),
                (IntPtr)(&queryHandle)
            );
            if (status != StatusCode.Ok)
            {
                throw new InvalidOperationException(
                    NativeErrors.Describe("Failed to read current render zones", status)
                );
            }
            if (hasZones == 0)
                return null;

            ZoneQuery query = dimension switch
            {
                1 => new ZoneQuery(ZoneQuery2D.FromNativeHandle(queryHandle)),
                2 => new ZoneQuery(ZoneQuery3D.FromNativeHandle(queryHandle)),
                _ => throw new InvalidOperationException($"Unknown native zone dimension {dimension}."),
            };
            EntityRef? anchorRef = hasAnchor != 0 && anchor.Bits != 0 ? new EntityRef(anchor) : null;
            return new CurrentRenderZones(query, anchorRef);
        }
    }

    public T Evaluate<T>(ZoneType<T> type, T @base, Func<T, bool>? eligibility = null) =>
        Query.Resolve(type, @base, eligibility);

    public void Dispose() => Query.Dispose();
}
