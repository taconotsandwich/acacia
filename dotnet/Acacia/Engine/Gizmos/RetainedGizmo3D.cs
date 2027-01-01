#nullable enable

using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Gizmos;

/// <summary>Retained 3D gizmo command builder stamped into scene views via <see cref="Gizmos3D.Stamp"/>.</summary>
public sealed class RetainedGizmo3D
{
    private readonly GizmoCommandWriter _writer = new(is2D: false);

    public bool IsEmpty => _writer.IsEmpty;

    public void Clear() => _writer.Clear();

    public GizmoScope3D WithStyle(GizmoStyle style) =>
        new(_writer, _writer.PushStyle(style, trackToken: true), isStyle: true);

    public GizmoScope3D WithColor(Color color) => WithStyle(_writer.CurrentStyle.WithColor(color));

    public GizmoScope3D WithLineWidth(float lineWidthPx) => WithStyle(_writer.CurrentStyle.WithLineWidth(lineWidthPx));

    public GizmoScope3D WithPose(NodePose3D pose) =>
        new(_writer, _writer.PushMatrix(GizmoCommandWriter.Pose3DToMatrix(pose), trackToken: true), isStyle: false);

    public void Line(Vector3 a, Vector3 b, Color color) => _writer.WriteLine3D(a, b, color);

    public void Ray(Vector3 origin, Vector3 direction, Color color) => _writer.WriteRay3D(origin, direction, color);

    public void Polyline(ReadOnlySpan<Vector3> points, bool closed, Color color) =>
        _writer.WritePolyline3D(points, closed, color);

    public void Circle(Vector3 center, Vector3 normal, float radius, Color color) =>
        _writer.WriteCircle3D(center, normal, radius, filled: false, color);

    public void CircleFilled(Vector3 center, Vector3 normal, float radius, Color color) =>
        _writer.WriteCircle3D(center, normal, radius, filled: true, color);

    public void WireBox(NodePose3D pose, Vector3 size, Color color) =>
        _writer.WriteBox3D(pose, size, filled: false, color);

    public void WireBox(Vector3 center, Vector3 size, Color color) =>
        _writer.WriteBox3D(new NodePose3D(center, Quaternion.Identity, Vector3.One), size, filled: false, color);

    public void BoxFilled(NodePose3D pose, Vector3 size, Color color) =>
        _writer.WriteBox3D(pose, size, filled: true, color);

    public void BoxFilled(Vector3 center, Vector3 size, Color color) =>
        _writer.WriteBox3D(new NodePose3D(center, Quaternion.Identity, Vector3.One), size, filled: true, color);

    public void WireSphere(Vector3 center, float radius, Color color) =>
        _writer.WriteSphere3D(center, radius, filled: false, color);

    public void SphereFilled(Vector3 center, float radius, Color color) =>
        _writer.WriteSphere3D(center, radius, filled: true, color);

    public void Arrow(Vector3 start, Vector3 end, float headSize, Color color) =>
        _writer.WriteArrow3D(start, end, headSize, color);

    public void Cross(Vector3 center, float size, Color color) => _writer.WriteCross3D(center, size, color);

    public void Marker(Vector3 position, float sizePx, GizmoMarkerShape shape, Color color) =>
        _writer.WriteMarker3D(position, sizePx, shape, color);

    /// <summary>Record an icon billboard of <paramref name="texture"/>; an empty texture records nothing.</summary>
    public void Icon(Vector3 position, TextureRef texture, float sizePx, Color tint) =>
        _writer.WriteIcon(position, texture, sizePx, tint);

    public void Label(Vector3 position, string text, Color color, float fontSizePx = 12f) =>
        _writer.WriteLabel(position, text, fontSizePx, color);

    internal GizmoCommandWriter Recording => _writer;

    internal ReadOnlySpan<byte> GetBodySpan() => _writer.GetBodySpan();

    internal ReadOnlySpan<byte> GetRecording() => _writer.GetRecording();
}
