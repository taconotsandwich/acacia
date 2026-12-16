namespace Acacia.Engine;

internal static unsafe class ZoneInterop
{
    internal delegate StatusCode ZoneHeaderCall(Entity entity, nint data);

    internal delegate StatusCode ZoneSetCall(Entity entity, nint data, nint points, uint pointCount);

    internal delegate StatusCode ZonePointsCall(
        Entity entity,
        ulong expectedRevision,
        nint outPoints,
        uint capacity,
        nint outRequired
    );

    internal static T ReadHeader<T>(Entity entity, ZoneHeaderCall getter, string failureMessage)
        where T : unmanaged
    {
        T data;
        Check(getter(entity, (nint)(&data)), failureMessage);
        return data;
    }

    internal static TPoint[] ReadPoints<TPoint>(
        Entity entity,
        ulong revision,
        uint count,
        ZonePointsCall getter,
        string failureMessage
    )
        where TPoint : unmanaged
    {
        if (count == 0)
            return Array.Empty<TPoint>();
        var points = new TPoint[checked((int)count)];
        uint required = 0;
        fixed (TPoint* ptr = points)
        {
            Check(getter(entity, revision, (nint)ptr, count, (nint)(&required)), failureMessage);
        }
        return points;
    }

    internal static void WriteData<TData, TPoint>(
        Entity entity,
        TData data,
        ReadOnlySpan<TPoint> points,
        ZoneSetCall setter,
        string failureMessage
    )
        where TData : unmanaged
        where TPoint : unmanaged
    {
        fixed (TPoint* ptr = points)
        {
            Check(setter(entity, (nint)(&data), (nint)ptr, (uint)points.Length), failureMessage);
        }
    }

    internal static void Check(StatusCode status, string failureMessage)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(failureMessage, status));
    }
}
