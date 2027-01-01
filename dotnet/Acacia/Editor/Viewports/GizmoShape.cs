using System.Numerics;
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
    float[]? Tip = null
)
{
    internal static float[] Of(Vector2 value) => new[] { value.X, value.Y };

    internal static float[] Of(Vector3 value) => new[] { value.X, value.Y, value.Z };

    internal static float[] Of(Quaternion value) => new[] { value.X, value.Y, value.Z, value.W };

    internal static float[] Of(Color color) => new[] { color.R, color.G, color.B, color.A };

    internal static IReadOnlyList<float[]> Of(ReadOnlySpan<Vector3> points)
    {
        var values = new float[points.Length][];
        for (int i = 0; i < values.Length; i++)
            values[i] = Of(points[i]);
        return values;
    }

    /// <summary>
    /// Whether every number in the shape is finite. JSON has no NaN or infinity, so the batch
    /// result can carry only a finite shape.
    /// </summary>
    internal bool IsFinite() =>
        Finite(Color)
        && Finite(From)
        && Finite(To)
        && Finite(Center)
        && Finite(Size)
        && Finite(Radius)
        && Finite(Normal)
        && Finite(Rotation)
        && Finite(Position)
        && Finite(HeadSize)
        && Finite(FromDir)
        && Finite(Angle)
        && Finite(Height)
        && (Points is null || Points.All(Finite))
        && Finite(Origin)
        && Finite(Length)
        && Finite(SizePx)
        && Finite(Direction)
        && Finite(Tip);

    private static bool Finite(float[]? values) => values is null || values.All(float.IsFinite);

    private static bool Finite(float? value) => value is not { } number || float.IsFinite(number);
}
