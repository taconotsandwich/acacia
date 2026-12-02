#nullable enable

using System;
using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine;

/// <summary>Retained 2D gizmo command builder stamped into scene views via <see cref="Gizmos2D.Asset"/>.</summary>
public sealed class GizmoAsset2D
{
    private readonly GizmoCommandWriter _writer = new(is2D: true);

    public bool IsEmpty => _writer.IsEmpty;

    public void Clear() => _writer.Clear();

    public GizmoScope2D WithStyle(GizmoStyle style) =>
        new(_writer, _writer.PushStyle(style, trackToken: true), isStyle: true);

    public GizmoScope2D WithColor(Color color) =>
        WithStyle(_writer.CurrentStyle.WithColor(color));

    public GizmoScope2D WithLineWidth(float lineWidthPx) =>
        WithStyle(_writer.CurrentStyle.WithLineWidth(lineWidthPx));

    public GizmoScope2D WithPose(NodePose2D pose) =>
        new(_writer, _writer.PushMatrix(GizmoCommandWriter.Pose2DToMatrix(pose), trackToken: true), isStyle: false);

    public void Line(Vector2 a, Vector2 b, Color color) => _writer.WriteLine2D(a, b, color);

    public void Ray(Vector2 origin, Vector2 direction, Color color) =>
        _writer.WriteRay2D(origin, direction, color);

    public void Polyline(ReadOnlySpan<Vector2> points, bool closed, Color color) =>
        _writer.WritePolyline2D(points, closed, color);

    public void Circle(Vector2 center, float radius, Color color) =>
        _writer.WriteCircle2D(center, radius, filled: false, color);

    public void CircleFilled(Vector2 center, float radius, Color color) =>
        _writer.WriteCircle2D(center, radius, filled: true, color);

    public void Rect(Vector2 center, Vector2 size, float angleRadians, Color color) =>
        _writer.WriteRect2D(center, size, angleRadians, filled: false, color);

    public void RectFilled(Vector2 center, Vector2 size, float angleRadians, Color color) =>
        _writer.WriteRect2D(center, size, angleRadians, filled: true, color);

    public void Polygon(ReadOnlySpan<Vector2> points, Color color) =>
        _writer.WritePolygon2D(points, filled: false, color);

    public void PolygonFilled(ReadOnlySpan<Vector2> points, Color color) =>
        _writer.WritePolygon2D(points, filled: true, color);

    public void Arrow(Vector2 start, Vector2 end, float headSize, Color color) =>
        _writer.WriteArrow2D(start, end, headSize, color);

    public void Cross(Vector2 center, float size, Color color) =>
        _writer.WriteCross2D(center, size, color);

    public void Marker(Vector2 position, float sizePx, GizmoMarkerShape shape, Color color) =>
        _writer.WriteMarker2D(position, sizePx, shape, color);

    public void Icon(Vector2 position, AssetId assetId, float sizePx, Color tint) =>
        _writer.WriteIcon(new Vector3(position, 0f), assetId, sizePx, tint);

    public void Label(Vector2 position, string text, Color color, float fontSizePx = 12f) =>
        _writer.WriteLabel(new Vector3(position, 0f), text, fontSizePx, color);

    internal ReadOnlySpan<byte> GetBodySpan() => _writer.GetBodySpan();
}

/// <summary>
/// Managed renderer helper submitting a retained <see cref="GizmoAsset2D"/> with tint and group filtering.
/// </summary>
public sealed class GizmoRenderer2D
{
    public GizmoAsset2D Asset { get; set; } = new();
    public Color Tint { get; set; } = Color.White;
    public bool Enabled { get; set; } = true;
    public GizmoGroup Group { get; set; } = GizmoGroup.General;
    public uint LayerMask { get; set; } = uint.MaxValue;

    public void Draw(NodePose2D pose)
    {
        if (!Enabled || Asset.IsEmpty)
            return;
        using GizmoScope2D styleScope = Gizmos2D.WithStyle(
            GizmoStyle.Default.WithColor(Tint).WithGroup(Group).WithLayerMask(LayerMask));
        Gizmos2D.Asset(pose, Asset);
    }
}
