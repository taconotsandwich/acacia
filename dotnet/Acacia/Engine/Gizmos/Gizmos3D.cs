#nullable enable

using System;
using System.Numerics;
using Acacia.Engine.Mathematics;
using AcaciaPlane = Acacia.Engine.Mathematics.Plane;

namespace Acacia.Engine;

/// <summary>RAII scope guard restoring style or transform state on <see cref="Gizmos3D"/>.</summary>
public readonly struct GizmoScope3D : IDisposable
{
    private readonly GizmoCommandWriter? _writer;
    private readonly ulong _token;
    private readonly bool _isStyle;

    internal GizmoScope3D(GizmoCommandWriter writer, ulong token, bool isStyle)
    {
        _writer = writer;
        _token = token;
        _isStyle = isStyle;
    }

    public void Dispose() => _writer?.PopScope(_token, _isStyle);
}

/// <summary>Immediate and timed 3D debug/gameplay gizmo drawing API.</summary>
public static class Gizmos3D
{
    [ThreadStatic]
    private static GizmoCommandWriter? t_writer;

    private static readonly Action s_flushAction = Flush;
    private static readonly Action s_discardAction = Discard;

    private static GizmoCommandWriter Writer
    {
        get
        {
            GizmoCommandWriter? writer = t_writer;
            if (writer is not null)
                return writer;
            writer = new GizmoCommandWriter(is2D: false);
            t_writer = writer;
            ScriptBridge.RegisterFrameFlush(s_flushAction, s_discardAction);
            return writer;
        }
    }

    /// <summary>Push an explicit <see cref="GizmoStyle"/> and restore it when disposed.</summary>
    public static GizmoScope3D WithStyle(GizmoStyle style) =>
        new(Writer, Writer.PushStyle(style, trackToken: true), isStyle: true);

    public static GizmoScope3D WithColor(Color color) =>
        WithStyle(Writer.CurrentStyle.WithColor(color));

    public static GizmoScope3D WithLineWidth(float lineWidthPx) =>
        WithStyle(Writer.CurrentStyle.WithLineWidth(lineWidthPx));

    public static GizmoScope3D WithDepthMode(GizmoDepthMode depthMode, float? occludedAlpha = null) =>
        WithStyle(Writer.CurrentStyle.WithDepthMode(depthMode, occludedAlpha));

    public static GizmoScope3D WithLineStyle(GizmoLineStyle lineStyle) =>
        WithStyle(Writer.CurrentStyle.WithLineStyle(lineStyle));

    public static GizmoScope3D WithJoin(GizmoLineJoin join) =>
        WithStyle(Writer.CurrentStyle.WithJoin(join));

    public static GizmoScope3D WithCap(GizmoCap cap) =>
        WithStyle(Writer.CurrentStyle.WithCap(cap));

    public static GizmoScope3D WithDashPeriod(float dashPeriodPx) =>
        WithStyle(Writer.CurrentStyle.WithDashPeriod(dashPeriodPx));

    public static GizmoScope3D WithDuration(float durationSeconds) =>
        WithStyle(Writer.CurrentStyle.WithDuration(durationSeconds));

    public static GizmoScope3D WithGroup(GizmoGroup group) =>
        WithStyle(Writer.CurrentStyle.WithGroup(group));

    public static GizmoScope3D WithLayerMask(uint layerMask) =>
        WithStyle(Writer.CurrentStyle.WithLayerMask(layerMask));

    public static GizmoScope3D WithPose(NodePose3D pose) =>
        WithMatrix(GizmoCommandWriter.Pose3DToMatrix(pose));

    public static GizmoScope3D WithMatrix(Matrix4x4 matrix) =>
        new(Writer, Writer.PushMatrix(matrix, trackToken: true), isStyle: false);

    public static void PushStyle(GizmoStyle style) => Writer.PushStyle(style);

    public static bool PopStyle() => Writer.PopStyle();

    public static void PushMatrix(Matrix4x4 matrix) => Writer.PushMatrix(matrix);

    public static bool PopMatrix() => Writer.PopMatrix();

    public static void Triangle(Vector3 a, Vector3 b, Vector3 c, Color color) =>
        Writer.WriteTriangle3D(a, b, c, color);

    public static void Line(Vector3 a, Vector3 b, Color color) => Writer.WriteLine3D(a, b, color);

    public static void Ray(Vector3 origin, Vector3 direction, Color color) =>
        Writer.WriteRay3D(origin, direction, color);

    public static void Polyline(ReadOnlySpan<Vector3> points, bool closed, Color color) =>
        Writer.WritePolyline3D(points, closed, color);

    public static void Circle(Vector3 center, Vector3 normal, float radius, Color color) =>
        Writer.WriteCircle3D(center, normal, radius, filled: false, color);

    public static void CircleFilled(Vector3 center, Vector3 normal, float radius, Color color) =>
        Writer.WriteCircle3D(center, normal, radius, filled: true, color);

    public static void Arc(
        Vector3 center,
        Vector3 normal,
        Vector3 startDirection,
        float radius,
        float sweepRadians,
        Color color) =>
        Writer.WriteArcOrSector3D(
            center, normal, startDirection, radius, sweepRadians, filled: false, color);

    public static void Sector(
        Vector3 center,
        Vector3 normal,
        Vector3 startDirection,
        float radius,
        float sweepRadians,
        Color color) =>
        Writer.WriteArcOrSector3D(
            center, normal, startDirection, radius, sweepRadians, filled: true, color);

    public static void WireBox(NodePose3D pose, Vector3 size, Color color) =>
        Writer.WriteBox3D(pose, size, filled: false, color);

    public static void WireBox(Vector3 center, Vector3 size, Color color) =>
        Writer.WriteBox3D(new NodePose3D(center, Quaternion.Identity, Vector3.One), size, filled: false, color);

    public static void BoxFilled(NodePose3D pose, Vector3 size, Color color) =>
        Writer.WriteBox3D(pose, size, filled: true, color);

    public static void BoxFilled(Vector3 center, Vector3 size, Color color) =>
        Writer.WriteBox3D(new NodePose3D(center, Quaternion.Identity, Vector3.One), size, filled: true, color);

    public static void Aabb(Aabb3D bounds, Color color) => Writer.WriteAabb3D(bounds, color);

    public static void WireSphere(Vector3 center, float radius, Color color) =>
        Writer.WriteSphere3D(center, radius, filled: false, color);

    public static void SphereFilled(Vector3 center, float radius, Color color) =>
        Writer.WriteSphere3D(center, radius, filled: true, color);

    public static void Capsule(NodePose3D pose, float radius, float halfHeight, Color color) =>
        Writer.WriteCapsuleOrCylinder3D(pose, radius, halfHeight, isCylinder: false, color);

    public static void Cylinder(NodePose3D pose, float radius, float halfHeight, Color color) =>
        Writer.WriteCapsuleOrCylinder3D(pose, radius, halfHeight, isCylinder: true, color);

    public static void Cone(
        Vector3 apex, Vector3 direction, float length, float angleRadians, Color color) =>
        Writer.WriteCone3D(apex, direction, length, angleRadians, color);

    public static void Frustum(Frustum frustum, Color color) => Writer.WriteFrustum3D(frustum, color);

    public static void Plane(Vector3 point, Vector3 normal, float size, Color color) =>
        Writer.WritePlane3D(point, normal, size, color);

    public static void Plane(AcaciaPlane plane, float size, Color color) =>
        Writer.WritePlane3D(plane, size, color);

    public static void Arrow(Vector3 start, Vector3 end, float headSize, Color color) =>
        Writer.WriteArrow3D(start, end, headSize, color);

    public static void Cross(Vector3 center, float size, Color color) =>
        Writer.WriteCross3D(center, size, color);

    public static void Marker(Vector3 position, float sizePx, GizmoMarkerShape shape, Color color) =>
        Writer.WriteMarker3D(position, sizePx, shape, color);

    public static void Grid(
        Vector3 origin, Vector3 normal, Vector2 cellSize, uint cellsX, uint cellsY, Color color) =>
        Writer.WriteGrid3D(origin, normal, cellSize, cellsX, cellsY, color);

    public static void Bezier(
        Vector3 p0, Vector3 p1, Vector3 p2, Vector3 p3, uint segments, Color color) =>
        Writer.WriteBezier3D(p0, p1, p2, p3, segments, color);

    public static void Axes(NodePose3D pose, float size) => Writer.WriteAxes3D(pose, size);

    public static void WireMesh(
        ReadOnlySpan<Vector3> vertices, ReadOnlySpan<uint> indices, Color color) =>
        Writer.WriteMesh3D(vertices, indices, filled: false, color);

    public static void MeshFilled(
        ReadOnlySpan<Vector3> vertices, ReadOnlySpan<uint> indices, Color color) =>
        Writer.WriteMesh3D(vertices, indices, filled: true, color);

    public static void Icon(Vector3 position, AssetId assetId, float sizePx, Color tint) =>
        Writer.WriteIcon(position, assetId, sizePx, tint);

    public static void Label(Vector3 position, string text, Color color, float fontSizePx = 12f) =>
        Writer.WriteLabel(position, text, fontSizePx, color);

    /// <summary>Stamp a retained <see cref="GizmoAsset3D"/> at <paramref name="pose"/>.</summary>
    public static void Asset(NodePose3D pose, GizmoAsset3D asset)
    {
        ArgumentNullException.ThrowIfNull(asset);
        ReadOnlySpan<byte> body = asset.GetBodySpan();
        if (asset.IsEmpty || body.IsEmpty)
            return;
        using GizmoScope3D _ = WithPose(pose);
        Writer.AppendRawBody(body);
    }

    /// <summary>Clear all buffered, immediate, and timed 3D gizmos.</summary>
    public static void Clear()
    {
        t_writer?.Clear();
        NativeErrors.ThrowIfFailed(NativeMethods.acacia_gizmos3d_clear(), "Gizmos3D.Clear failed");
    }

    internal static void Flush() => t_writer?.FlushToNative();

    private static void Discard() => t_writer?.Clear();

    internal static void ResetForTests() => t_writer?.Clear();

    internal static byte[] CaptureAndResetForTests() => Writer.CopyStreamAndReset();
}
