using Acacia.Engine.Curves;
using Acacia.Engine.Zones;

namespace Acacia.Engine;

internal static unsafe class ZoneInterop
{
    internal delegate StatusCode ZoneFalloffSetCall(
        Entity entity,
        nint keys,
        uint count,
        byte interpolation,
        byte preExtrapolation,
        byte postExtrapolation
    );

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

    /// <summary>
    /// The falloff curve of a zone, normalized over [0, 1], or null for a zone
    /// that has none and fades linearly.
    /// </summary>
    internal static Curve<float>? ReadFalloff(
        Entity entity,
        Curve<float>.ScalarGetCall<Entity> getter,
        string failureMessage
    )
    {
        Curve<float> falloff = Curve<float>.ReadScalarNative(entity, getter, normalized: true, failureMessage);
        return falloff.IsEmpty ? null : falloff;
    }

    internal static void WriteFalloff(
        Entity entity,
        Curve<float>? falloff,
        ZoneFalloffSetCall setter,
        string typeName,
        string failureMessage
    )
    {
        RequireFalloff(falloff, typeName);
        if (falloff is null)
        {
            Check(setter(entity, 0, 0, 0, 0, 0), failureMessage);
            return;
        }
        ReadOnlySpan<FfiCurveKey> keys = falloff.NativeKeys;
        fixed (FfiCurveKey* ptr = keys)
        {
            Check(
                setter(
                    entity,
                    (nint)ptr,
                    checked((uint)keys.Length),
                    (byte)falloff.Interpolation,
                    (byte)falloff.PreExtrapolation,
                    (byte)falloff.PostExtrapolation
                ),
                failureMessage
            );
        }
    }

    /// <summary>
    /// Reject a falloff that is not a curve normalized over [0, 1], the
    /// distance across the blend band it is sampled at.
    /// </summary>
    internal static void RequireFalloff(Curve<float>? falloff, string typeName)
    {
        if (falloff is not null && !falloff.IsNormalized)
            throw new ZoneException(
                ZoneErrorCode.InvalidValue,
                "Falloff must be a curve normalized over [0, 1].",
                typeName: typeName,
                field: "falloff"
            );
    }

    internal static void Check(StatusCode status, string failureMessage)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(failureMessage, status));
    }
}
