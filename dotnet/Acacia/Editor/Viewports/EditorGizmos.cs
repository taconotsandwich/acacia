using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

/// <summary>
/// Shapes a <see cref="DrawGizmoAttribute"/> method draws in the Viewport, in world space, by the names
/// and sizes of <see cref="Gizmos3D"/>. Shapes are depth-tested (hidden behind 3D geometry) in the 3D
/// view and drawn on top in the 2D view. The editor theme's text color is used unless a color is given.
/// </summary>
public static class EditorGizmos
{
    private static readonly Color DefaultColor = new(0xec / 255f, 0xec / 255f, 0xf2 / 255f, 1f);

    public static void Line(Vector3 a, Vector3 b, Color? color = null) =>
        Add(new GizmoShape("line", Of(color), From: GizmoShape.Of(a), To: GizmoShape.Of(b)));

    /// <summary>A connected sequence of points, whose ends join when <paramref name="closed"/>.</summary>
    public static void Polyline(ReadOnlySpan<Vector3> points, bool closed, Color? color = null) =>
        Add(new GizmoShape("polyline", Of(color), Points: GizmoShape.Of(points), Closed: closed));

    /// <summary>A circle around <paramref name="center"/> in the plane facing <paramref name="normal"/>.</summary>
    public static void Circle(Vector3 center, Vector3 normal, float radius, Color? color = null) =>
        Add(
            new GizmoShape(
                "wireDisc",
                Of(color),
                Center: GizmoShape.Of(center),
                Radius: radius,
                Normal: GizmoShape.Of(NonZero(normal, nameof(normal)))
            )
        );

    /// <summary>
    /// The part of a circle that turns <paramref name="sweepRadians"/> about <paramref name="normal"/>, from
    /// <paramref name="startDirection"/>.
    /// </summary>
    public static void Arc(
        Vector3 center,
        Vector3 normal,
        Vector3 startDirection,
        float radius,
        float sweepRadians,
        Color? color = null
    ) =>
        Add(
            new GizmoShape(
                "arc",
                Of(color),
                Center: GizmoShape.Of(center),
                Radius: radius,
                Normal: GizmoShape.Of(NonZero(normal, nameof(normal))),
                FromDir: GizmoShape.Of(NonZero(startDirection, nameof(startDirection))),
                Angle: sweepRadians
            )
        );

    /// <summary>
    /// The edges of the box <paramref name="size"/> across, scaled and turned by <paramref name="pose"/>.
    /// </summary>
    public static void WireBox(NodePose3D pose, Vector3 size, Color? color = null) =>
        Add(
            new GizmoShape(
                "wireBox",
                Of(color),
                Center: GizmoShape.Of(pose.Position),
                Size: GizmoShape.Of(size * pose.Scale),
                Rotation: Rotation(pose)
            )
        );

    /// <summary>The edges of the axis-aligned box <paramref name="size"/> across.</summary>
    public static void WireBox(Vector3 center, Vector3 size, Color? color = null) =>
        Add(new GizmoShape("wireCube", Of(color), Center: GizmoShape.Of(center), Size: GizmoShape.Of(size)));

    /// <summary>A filled <see cref="WireBox(NodePose3D, Vector3, Color?)"/>.</summary>
    public static void BoxFilled(NodePose3D pose, Vector3 size, Color? color = null) =>
        Add(
            new GizmoShape(
                "box",
                Of(color),
                Center: GizmoShape.Of(pose.Position),
                Size: GizmoShape.Of(size * pose.Scale),
                Rotation: Rotation(pose)
            )
        );

    /// <summary>A filled <see cref="WireBox(Vector3, Vector3, Color?)"/>.</summary>
    public static void BoxFilled(Vector3 center, Vector3 size, Color? color = null) =>
        Add(
            new GizmoShape(
                "box",
                Of(color),
                Center: GizmoShape.Of(center),
                Size: GizmoShape.Of(size),
                Rotation: GizmoShape.Of(Quaternion.Identity)
            )
        );

    public static void WireSphere(Vector3 center, float radius, Color? color = null) =>
        Add(new GizmoShape("wireSphere", Of(color), Center: GizmoShape.Of(center), Radius: radius));

    public static void SphereFilled(Vector3 center, float radius, Color? color = null) =>
        Add(new GizmoShape("sphere", Of(color), Center: GizmoShape.Of(center), Radius: radius));

    /// <summary>
    /// A capsule along the local Y axis of <paramref name="pose"/>. <paramref name="halfHeight"/> is half the
    /// straight part between the caps, so the capsule is <c>2 * (halfHeight + radius)</c> tall.
    /// </summary>
    public static void Capsule(NodePose3D pose, float radius, float halfHeight, Color? color = null) =>
        Add(
            new GizmoShape(
                "capsule",
                Of(color),
                Center: GizmoShape.Of(pose.Position),
                Radius: radius,
                Rotation: Rotation(pose),
                Height: 2f * (halfHeight + radius)
            )
        );

    /// <summary>A cylinder <c>2 * halfHeight</c> tall along the local Y axis of <paramref name="pose"/>.</summary>
    public static void Cylinder(NodePose3D pose, float radius, float halfHeight, Color? color = null) =>
        Add(
            new GizmoShape(
                "cylinder",
                Of(color),
                Center: GizmoShape.Of(pose.Position),
                Radius: radius,
                Rotation: Rotation(pose),
                Height: 2f * halfHeight
            )
        );

    /// <summary>
    /// A cone that opens from <paramref name="apex"/> along <paramref name="direction"/>. Its sides are
    /// <paramref name="angleRadians"/> apart, which is less than a half turn.
    /// </summary>
    public static void Cone(Vector3 apex, Vector3 direction, float length, float angleRadians, Color? color = null)
    {
        if (angleRadians is not (>= 0f and < MathF.PI))
        {
            throw new ArgumentOutOfRangeException(
                nameof(angleRadians),
                angleRadians,
                "A gizmo cone angle is from 0 to less than pi."
            );
        }

        Add(
            new GizmoShape(
                "cone",
                Of(color),
                Radius: length * MathF.Tan(angleRadians * 0.5f),
                Height: length,
                Direction: GizmoShape.Of(NonZero(direction, nameof(direction))),
                Tip: GizmoShape.Of(apex)
            )
        );
    }

    public static void Arrow(Vector3 start, Vector3 end, float headSize, Color? color = null) =>
        Add(new GizmoShape("arrow", Of(color), From: GizmoShape.Of(start), To: GizmoShape.Of(end), HeadSize: headSize));

    /// <summary>Three axis-aligned lines through <paramref name="center"/>.</summary>
    public static void Cross(Vector3 center, float size, Color? color = null) =>
        Add(new GizmoShape("cross", Of(color), Center: GizmoShape.Of(center), Length: size));

    /// <summary>A marker <paramref name="sizePx"/> logical pixels across, at any distance.</summary>
    public static void Marker(Vector3 position, float sizePx, GizmoMarkerShape shape, Color? color = null) =>
        Add(
            new GizmoShape(
                "marker",
                Of(color),
                Position: GizmoShape.Of(position),
                SizePx: sizePx,
                Shape: MarkerShapeName(shape)
            )
        );

    /// <summary>The axes of <paramref name="pose"/>, each <paramref name="size"/> long in its own color.</summary>
    public static void Axes(NodePose3D pose, float size) =>
        Add(
            new GizmoShape(
                "axes",
                Color: null,
                Rotation: Rotation(pose),
                Origin: GizmoShape.Of(pose.Position),
                Length: size
            )
        );

    /// <summary>Text at <paramref name="position"/>, at the same size from any distance.</summary>
    public static void Label(Vector3 position, string text, Color? color = null, float fontSizePx = 12f)
    {
        ArgumentNullException.ThrowIfNull(text);
        Add(new GizmoShape("label", Of(color), Position: GizmoShape.Of(position), Text: text, SizePx: fontSizePx));
    }

    private static void Add(GizmoShape shape) => GizmoDrawers.Add(shape);

    private static float[] Of(Color? color) => GizmoShape.Of(color ?? DefaultColor);

    private static string MarkerShapeName(GizmoMarkerShape shape) =>
        shape switch
        {
            GizmoMarkerShape.Dot => "dot",
            GizmoMarkerShape.Ring => "ring",
            GizmoMarkerShape.Diamond => "diamond",
            GizmoMarkerShape.Cross => "cross",
            GizmoMarkerShape.Square => "square",
            GizmoMarkerShape.SquareOutline => "squareOutline",
            _ => throw new ArgumentOutOfRangeException(nameof(shape), shape, "Unknown gizmo marker shape."),
        };

    private static Vector3 NonZero(Vector3 vector, string name) =>
        vector == Vector3.Zero ? throw new ArgumentException("A gizmo vector must not be zero.", name) : vector;

    private static float[] Rotation(NodePose3D pose) =>
        pose.Rotation == default
            ? throw new ArgumentException("A gizmo rotation must not be zero.", nameof(pose))
            : GizmoShape.Of(pose.Rotation);
}
