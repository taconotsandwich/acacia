#nullable enable

using System;
using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine;

/// <summary>RAII scope guard restoring style or transform state on <see cref="Gizmos2D"/>.</summary>
public readonly struct GizmoScope2D : IDisposable
{
    private readonly GizmoCommandWriter? _writer;
    private readonly ulong _token;
    private readonly bool _isStyle;

    internal GizmoScope2D(GizmoCommandWriter writer, ulong token, bool isStyle)
    {
        _writer = writer;
        _token = token;
        _isStyle = isStyle;
    }

    public void Dispose() => _writer?.PopScope(_token, _isStyle);
}

/// <summary>Immediate and timed 2D debug/gameplay gizmo drawing API.</summary>
public static class Gizmos2D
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
            writer = new GizmoCommandWriter(is2D: true);
            t_writer = writer;
            ScriptBridge.RegisterFrameFlush(s_flushAction, s_discardAction);
            return writer;
        }
    }

    /// <summary>Push an explicit <see cref="GizmoStyle"/> and restore it when disposed.</summary>
    public static GizmoScope2D WithStyle(GizmoStyle style) =>
        new(Writer, Writer.PushStyle(style, trackToken: true), isStyle: true);

    public static GizmoScope2D WithColor(Color color) =>
        WithStyle(Writer.CurrentStyle.WithColor(color));

    public static GizmoScope2D WithLineWidth(float lineWidthPx) =>
        WithStyle(Writer.CurrentStyle.WithLineWidth(lineWidthPx));

    public static GizmoScope2D WithDepthMode(GizmoDepthMode depthMode, float? occludedAlpha = null) =>
        WithStyle(Writer.CurrentStyle.WithDepthMode(depthMode, occludedAlpha));

    public static GizmoScope2D WithLineStyle(GizmoLineStyle lineStyle) =>
        WithStyle(Writer.CurrentStyle.WithLineStyle(lineStyle));

    public static GizmoScope2D WithJoin(GizmoLineJoin join) =>
        WithStyle(Writer.CurrentStyle.WithJoin(join));

    public static GizmoScope2D WithCap(GizmoCap cap) =>
        WithStyle(Writer.CurrentStyle.WithCap(cap));

    public static GizmoScope2D WithDashPeriod(float dashPeriodPx) =>
        WithStyle(Writer.CurrentStyle.WithDashPeriod(dashPeriodPx));

    public static GizmoScope2D WithDuration(float durationSeconds) =>
        WithStyle(Writer.CurrentStyle.WithDuration(durationSeconds));

    public static GizmoScope2D WithGroup(GizmoGroup group) =>
        WithStyle(Writer.CurrentStyle.WithGroup(group));

    public static GizmoScope2D WithLayerMask(uint layerMask) =>
        WithStyle(Writer.CurrentStyle.WithLayerMask(layerMask));

    public static GizmoScope2D WithPose(NodePose2D pose) =>
        WithMatrix(GizmoCommandWriter.Pose2DToMatrix(pose));

    public static GizmoScope2D WithMatrix(Matrix4x4 matrix) =>
        new(Writer, Writer.PushMatrix(matrix, trackToken: true), isStyle: false);

    public static void PushStyle(GizmoStyle style) => Writer.PushStyle(style);

    public static bool PopStyle() => Writer.PopStyle();

    public static void PushMatrix(Matrix4x4 matrix) => Writer.PushMatrix(matrix);

    public static bool PopMatrix() => Writer.PopMatrix();

    public static void Triangle(Vector2 a, Vector2 b, Vector2 c, Color color) =>
        Writer.WriteTriangle2D(a, b, c, color);

    public static void Line(Vector2 a, Vector2 b, Color color) => Writer.WriteLine2D(a, b, color);

    public static void Ray(Vector2 origin, Vector2 direction, Color color) =>
        Writer.WriteRay2D(origin, direction, color);

    public static void Polyline(ReadOnlySpan<Vector2> points, bool closed, Color color) =>
        Writer.WritePolyline2D(points, closed, color);

    public static void Circle(Vector2 center, float radius, Color color) =>
        Writer.WriteCircle2D(center, radius, filled: false, color);

    public static void CircleFilled(Vector2 center, float radius, Color color) =>
        Writer.WriteCircle2D(center, radius, filled: true, color);

    public static void Arc(
        Vector2 center, float radius, float startAngleRadians, float sweepRadians, Color color) =>
        Writer.WriteArcOrSector2D(center, radius, startAngleRadians, sweepRadians, filled: false, color);

    public static void Sector(
        Vector2 center, float radius, float startAngleRadians, float sweepRadians, Color color) =>
        Writer.WriteArcOrSector2D(center, radius, startAngleRadians, sweepRadians, filled: true, color);

    public static void Annulus(
        Vector2 center,
        float innerRadius,
        float outerRadius,
        float startAngleRadians,
        float sweepRadians,
        Color color) =>
        Writer.WriteAnnulus2D(center, innerRadius, outerRadius, startAngleRadians, sweepRadians, color);

    public static void Rect(Vector2 center, Vector2 size, Color color) =>
        Writer.WriteRect2D(center, size, 0f, filled: false, color);

    public static void Rect(Vector2 center, Vector2 size, float angleRadians, Color color) =>
        Writer.WriteRect2D(center, size, angleRadians, filled: false, color);

    public static void RectFilled(Vector2 center, Vector2 size, Color color) =>
        Writer.WriteRect2D(center, size, 0f, filled: true, color);

    public static void RectFilled(Vector2 center, Vector2 size, float angleRadians, Color color) =>
        Writer.WriteRect2D(center, size, angleRadians, filled: true, color);

    public static void Aabb(Aabb2D bounds, Color color) => Writer.WriteAabb2D(bounds, color);

    public static void Capsule(
        Vector2 center, float radius, float halfHeight, float angleRadians, Color color) =>
        Writer.WriteCapsule2D(center, radius, halfHeight, angleRadians, color);

    public static void Polygon(ReadOnlySpan<Vector2> points, Color color) =>
        Writer.WritePolygon2D(points, filled: false, color);

    public static void PolygonFilled(ReadOnlySpan<Vector2> points, Color color) =>
        Writer.WritePolygon2D(points, filled: true, color);

    public static void Arrow(Vector2 start, Vector2 end, float headSize, Color color) =>
        Writer.WriteArrow2D(start, end, headSize, color);

    public static void Cross(Vector2 center, float size, Color color) =>
        Writer.WriteCross2D(center, size, color);

    public static void Marker(Vector2 position, float sizePx, GizmoMarkerShape shape, Color color) =>
        Writer.WriteMarker2D(position, sizePx, shape, color);

    public static void Grid(Vector2 center, Vector2 cellSize, uint cellsX, uint cellsY, Color color) =>
        Writer.WriteGrid2D(center, cellSize, cellsX, cellsY, color);

    public static void Bezier(
        Vector2 p0, Vector2 p1, Vector2 p2, Vector2 p3, uint segments, Color color) =>
        Writer.WriteBezier2D(p0, p1, p2, p3, segments, color);

    public static void Axes(NodePose2D pose, float size) => Writer.WriteAxes2D(pose, size);

    public static void Icon(Vector2 position, AssetId assetId, float sizePx, Color tint) =>
        Writer.WriteIcon(new Vector3(position, 0f), assetId, sizePx, tint);

    public static void Label(Vector2 position, string text, Color color, float fontSizePx = 12f) =>
        Writer.WriteLabel(new Vector3(position, 0f), text, fontSizePx, color);

    /// <summary>Stamp a retained <see cref="GizmoAsset2D"/> at <paramref name="pose"/>.</summary>
    public static void Asset(NodePose2D pose, GizmoAsset2D asset)
    {
        ArgumentNullException.ThrowIfNull(asset);
        ReadOnlySpan<byte> body = asset.GetBodySpan();
        if (asset.IsEmpty || body.IsEmpty)
            return;
        using GizmoScope2D _ = WithPose(pose);
        Writer.AppendRawBody(body);
    }

    /// <summary>Clear all buffered, immediate, and timed 2D gizmos.</summary>
    public static void Clear()
    {
        t_writer?.Clear();
        NativeErrors.ThrowIfFailed(NativeMethods.acacia_gizmos2d_clear(), "Gizmos2D.Clear failed");
    }

    internal static void Flush() => t_writer?.FlushToNative();

    private static void Discard() => t_writer?.Clear();

    internal static void ResetForTests() => t_writer?.Clear();

    internal static byte[] CaptureAndResetForTests() => Writer.CopyStreamAndReset();
}
