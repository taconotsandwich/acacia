#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

/// <summary>Prepared, scale-baked 2D zone geometry backed by native <c>acacia-zone</c>.</summary>
public sealed class ZoneGeometry2D : IDisposable
{
    private ulong _handle;
    private bool _disposed;

    private ZoneGeometry2D(ulong handle) => _handle = handle;

    private ulong Handle => _disposed || _handle == 0
        ? throw new ZoneError(ZoneErrorCode.StaleHandle, "Zone geometry handle was disposed.")
        : _handle;

    public static unsafe ZoneGeometry2D Prepare(
        ZoneShape2D shape,
        Vector2 translation,
        float rotation,
        Vector2 scale)
    {
        ArgumentNullException.ThrowIfNull(shape);
        shape.Validate();
        ZoneShapeValidation.ValidatePlacement2D(shape, translation, rotation, scale);

        FfiZoneShape2D tag;
        Vec2 size = default;
        float radius = 0f;
        float halfHeight = 0f;
        ReadOnlySpan<Vector2> points = ReadOnlySpan<Vector2>.Empty;
        switch (shape)
        {
            case ZoneShape2D.Global:
                tag = FfiZoneShape2D.Global;
                break;
            case ZoneShape2D.Rect rect:
                tag = FfiZoneShape2D.Rect;
                size = new Vec2 { X = rect.Size.X, Y = rect.Size.Y };
                break;
            case ZoneShape2D.Circle circle:
                tag = FfiZoneShape2D.Circle;
                radius = circle.Radius;
                break;
            case ZoneShape2D.Capsule capsule:
                tag = FfiZoneShape2D.Capsule;
                radius = capsule.Radius;
                halfHeight = capsule.HalfHeight;
                break;
            case ZoneShape2D.Polygon polygon:
                tag = FfiZoneShape2D.Polygon;
                points = polygon.PointSpan;
                break;
            default:
                throw new ZoneError(ZoneErrorCode.InvalidShape, "Unsupported 2D zone shape.");
        }

        ulong handle = 0;
        fixed (Vector2* ptsPtr = points)
        {
            ZoneNative.Check(NativeMethods.acacia_zone_geometry2d_prepare(
                tag,
                size,
                radius,
                halfHeight,
                (IntPtr)ptsPtr,
                (uint)points.Length,
                new Vec2 { X = translation.X, Y = translation.Y },
                rotation,
                new Vec2 { X = scale.X, Y = scale.Y },
                (IntPtr)(&handle)));
        }
        return new ZoneGeometry2D(handle);
    }

    public unsafe ZoneProjection2D Project(Vector2 point)
    {
        if (!float.IsFinite(point.X) || !float.IsFinite(point.Y))
            throw new ZoneError(ZoneErrorCode.InvalidValue, "Projection point must be finite.", field: "point");
        FfiZoneProjection2D proj = default;
        ZoneNative.Check(NativeMethods.acacia_zone_geometry2d_project(
            Handle,
            new Vec2 { X = point.X, Y = point.Y },
            (IntPtr)(&proj)));
        return new ZoneProjection2D(
            new Vector2(proj.Point.X, proj.Point.Y),
            proj.Inside != 0,
            proj.Distance);
    }

    public unsafe ZoneBounds2D? Bounds
    {
        get
        {
            byte hasBounds = 0;
            FfiZoneBounds2D bounds = default;
            ZoneNative.Check(NativeMethods.acacia_zone_geometry2d_bounds(
                Handle,
                (IntPtr)(&hasBounds),
                (IntPtr)(&bounds)));
            return hasBounds == 0
                ? null
                : new ZoneBounds2D(
                    new Vector2(bounds.Min.X, bounds.Min.Y),
                    new Vector2(bounds.Max.X, bounds.Max.Y));
        }
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        if (_handle != 0)
        {
            ulong handle = _handle;
            _handle = 0;
            ZoneNative.Check(NativeMethods.acacia_zone_geometry2d_release(handle));
        }
    }
}
