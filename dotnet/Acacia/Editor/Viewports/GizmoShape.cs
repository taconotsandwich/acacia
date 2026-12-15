using System.Numerics;
using System.Text.Json.Serialization;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

/// <summary>
/// A shape in world space, tagged by <see cref="Kind"/>; <see cref="Color"/> is straight RGBA and
/// <see cref="Rotation"/> a quaternion as x, y, z, w.
/// </summary>
internal sealed record GizmoShape(
    string Kind,
    float[]? Color = null,
    float[]? From = null,
    float[]? To = null,
    float[]? Center = null,
    float[]? Size = null,
    float? Radius = null,
    float[]? Normal = null,
    float[]? Rotation = null,
    float[]? Position = null,
    float? HeadSize = null,
    float[]? FromDir = null,
    float? Angle = null,
    float? Height = null,
    IReadOnlyList<float[]>? Points = null,
    bool? Closed = null,
    float[]? Origin = null,
    float? Length = null,
    float? SizePx = null,
    string? Shape = null,
    string? Text = null,
    float[]? Direction = null,
    float[]? Tip = null)
{
    internal static float[] Of(Vector2 value) => new[] { value.X, value.Y };

    internal static float[] Of(Vector3 value) => new[] { value.X, value.Y, value.Z };

    internal static float[] Of(Quaternion value) => new[] { value.X, value.Y, value.Z, value.W };

    internal static float[] Of(Color color) => new[] { color.R, color.G, color.B, color.A };

    internal static IReadOnlyList<float[]> Of(IReadOnlyList<Vector3> points) =>
        points.Select(Of).ToArray();
}
