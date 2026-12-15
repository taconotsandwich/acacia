#nullable enable

using System;
using System.Numerics;
using Acacia.Engine.Mathematics;
using AcaciaPlane = Acacia.Engine.Mathematics.Plane;

namespace Acacia.Engine;

internal sealed partial class GizmoCommandWriter
{
    private static void RequireValidStyle(GizmoStyle style)
    {
        RequireValidColor(style.Color, nameof(style));
        RuntimeReferenceGuards.RequirePositive(style.LineWidthPx, nameof(style));
        EnumGuards.ThrowIfUndefined(style.DepthMode, nameof(style));
        EnumGuards.ThrowIfUndefined(style.LineStyle, nameof(style));
        EnumGuards.ThrowIfUndefined(style.Join, nameof(style));
        EnumGuards.ThrowIfUndefined(style.Cap, nameof(style));
        RuntimeReferenceGuards.RequirePositive(style.DashPeriodPx, nameof(style));
        RuntimeReferenceGuards.RequireNonNegative(style.DurationSeconds, nameof(style));
        GizmoValidation.RequireUnitInterval(style.OccludedAlpha, nameof(style));
    }

    private static void RequireValidColor(Color color, string name)
    {
        RuntimeReferenceGuards.RequireFinite(color.R, name);
        RuntimeReferenceGuards.RequireFinite(color.G, name);
        RuntimeReferenceGuards.RequireFinite(color.B, name);
        RuntimeReferenceGuards.RequireFinite(color.A, name);
    }

    private static void RequireElementCount(int count, string name)
    {
        if ((uint)count > MaxCommandElements)
            throw new ArgumentOutOfRangeException(
                name,
                count,
                $"{name} element count must not exceed {MaxCommandElements}."
            );
    }

    private static void RequirePlane(AcaciaPlane plane, string name)
    {
        RequireFinite(plane.Normal, name);
        RuntimeReferenceGuards.RequireFinite(plane.D, name);
    }

    private static void RequireFinite(Vector2 v, string name)
    {
        RuntimeReferenceGuards.RequireFinite(v.X, name);
        RuntimeReferenceGuards.RequireFinite(v.Y, name);
    }

    private static void RequireFinite(Vector3 v, string name)
    {
        RuntimeReferenceGuards.RequireFinite(v.X, name);
        RuntimeReferenceGuards.RequireFinite(v.Y, name);
        RuntimeReferenceGuards.RequireFinite(v.Z, name);
    }

    private static void RequireNonNegative(Vector2 v, string name)
    {
        RuntimeReferenceGuards.RequireNonNegative(v.X, name);
        RuntimeReferenceGuards.RequireNonNegative(v.Y, name);
    }

    private static void RequireNonNegative(Vector3 v, string name)
    {
        RuntimeReferenceGuards.RequireNonNegative(v.X, name);
        RuntimeReferenceGuards.RequireNonNegative(v.Y, name);
        RuntimeReferenceGuards.RequireNonNegative(v.Z, name);
    }

    private static void RequireFiniteAll(ReadOnlySpan<Vector2> values, string name)
    {
        for (int i = 0; i < values.Length; i++)
            RequireFinite(values[i], name);
    }

    private static void RequireFiniteAll(ReadOnlySpan<Vector3> values, string name)
    {
        for (int i = 0; i < values.Length; i++)
            RequireFinite(values[i], name);
    }

    private static void RequireFinite4(float a, float b, float c, float d, string name)
    {
        RuntimeReferenceGuards.RequireFinite(a, name);
        RuntimeReferenceGuards.RequireFinite(b, name);
        RuntimeReferenceGuards.RequireFinite(c, name);
        RuntimeReferenceGuards.RequireFinite(d, name);
    }

    private static void RequireFinite(Matrix4x4 m, string name)
    {
        RequireFinite4(m.M11, m.M12, m.M13, m.M14, name);
        RequireFinite4(m.M21, m.M22, m.M23, m.M24, name);
        RequireFinite4(m.M31, m.M32, m.M33, m.M34, name);
        RequireFinite4(m.M41, m.M42, m.M43, m.M44, name);
    }

    private enum GizmoOpcode : byte
    {
        PushStyle = 0x01,
        PopStyle = 0x02,
        PushMatrix = 0x03,
        PopMatrix = 0x04,
        Line2D = 0x10,
        Ray2D = 0x11,
        Polyline2D = 0x12,
        Circle2D = 0x13,
        CircleFilled2D = 0x14,
        Arc2D = 0x15,
        Sector2D = 0x16,
        Annulus2D = 0x17,
        Rect2D = 0x18,
        RectFilled2D = 0x19,
        Capsule2D = 0x1A,
        Polygon2D = 0x1B,
        Arrow2D = 0x1C,
        Cross2D = 0x1D,
        Marker2D = 0x1E,
        Grid2D = 0x1F,
        Bezier2D = 0x20,
        Axes2D = 0x21,
        Triangle2D = 0x22,
        Line3D = 0x30,
        Ray3D = 0x31,
        Polyline3D = 0x32,
        Circle3D = 0x33,
        CircleFilled3D = 0x34,
        Arc3D = 0x35,
        Sector3D = 0x36,
        WireBox3D = 0x37,
        Box3D = 0x38,
        WireSphere3D = 0x39,
        Sphere3D = 0x3A,
        Capsule3D = 0x3B,
        Cylinder3D = 0x3C,
        Cone3D = 0x3D,
        Frustum3D = 0x3E,
        Plane3D = 0x3F,
        Arrow3D = 0x40,
        Cross3D = 0x41,
        Marker3D = 0x42,
        Grid3D = 0x43,
        Axes3D = 0x44,
        Bezier3D = 0x45,
        WireMesh3D = 0x46,
        Mesh3D = 0x47,
        Triangle3D = 0x48,
        Icon = 0x50,
        Label = 0x51,
    }
}
