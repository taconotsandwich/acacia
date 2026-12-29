using System.Numerics;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

/// <summary>
/// Shapes a <see cref="DrawGizmoAttribute"/> method draws in the Viewport, in
/// world space. Shapes are depth-tested (hidden behind 3D geometry) in the 3D
/// view and drawn on top in the 2D view. The editor theme's text color is
/// used unless a color is given.
/// </summary>
public static class EditorGizmos
{
    private static readonly Color DefaultColor = new(0xec / 255f, 0xec / 255f, 0xf2 / 255f, 1f);

    public static void DrawLine(Vector3 from, Vector3 to, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "line",
                GizmoShape.Of(color ?? DefaultColor),
                From: GizmoShape.Of(from),
                To: GizmoShape.Of(to)
            )
        );

    public static void DrawWireCube(Vector3 center, Vector3 size, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "wireCube",
                GizmoShape.Of(color ?? DefaultColor),
                Center: GizmoShape.Of(center),
                Size: GizmoShape.Of(size)
            )
        );

    public static void DrawWireSphere(Vector3 center, float radius, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "wireSphere",
                GizmoShape.Of(color ?? DefaultColor),
                Center: GizmoShape.Of(center),
                Radius: radius
            )
        );

    /// <summary>
    /// A <paramref name="size"/> box around <paramref name="center"/> turned by <paramref name="rotation"/>.
    /// </summary>
    public static void DrawWireBox(Vector3 center, Quaternion rotation, Vector3 size, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "wireBox",
                GizmoShape.Of(color ?? DefaultColor),
                Center: GizmoShape.Of(center),
                Size: GizmoShape.Of(size),
                Rotation: GizmoShape.Of(NonZero(rotation, nameof(rotation)))
            )
        );

    /// <summary>
    /// A circle of <paramref name="radius"/> around <paramref name="center"/> in the plane facing
    /// <paramref name="normal"/>.
    /// </summary>
    public static void DrawWireDisc(Vector3 center, Vector3 normal, float radius, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "wireDisc",
                GizmoShape.Of(color ?? DefaultColor),
                Center: GizmoShape.Of(center),
                Radius: radius,
                Normal: GizmoShape.Of(
                    normal == Vector3.Zero
                        ? throw new ArgumentException("A gizmo normal must not be zero.", nameof(normal))
                        : normal
                )
            )
        );

    /// <summary>
    /// A <paramref name="size"/> rectangle around <paramref name="center"/> in the local XY plane of
    /// <paramref name="rotation"/>, facing its +Z.
    /// </summary>
    public static void DrawWireRect(Vector3 center, Quaternion rotation, Vector2 size, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "wireRect",
                GizmoShape.Of(color ?? DefaultColor),
                Center: GizmoShape.Of(center),
                Size: GizmoShape.Of(size),
                Rotation: GizmoShape.Of(NonZero(rotation, nameof(rotation)))
            )
        );

    /// <summary>A marker of fixed screen size at <paramref name="position"/>.</summary>
    public static void DrawPoint(Vector3 position, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape("point", GizmoShape.Of(color ?? DefaultColor), Position: GizmoShape.Of(position))
        );

    /// <summary>A filled oriented box around <paramref name="center"/> turned by <paramref name="rotation"/>.</summary>
    public static void DrawBox(Vector3 center, Quaternion rotation, Vector3 size, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "box",
                GizmoShape.Of(color ?? DefaultColor),
                Center: GizmoShape.Of(center),
                Size: GizmoShape.Of(size),
                Rotation: GizmoShape.Of(NonZero(rotation, nameof(rotation)))
            )
        );

    /// <summary>A filled sphere of <paramref name="radius"/> around <paramref name="center"/>.</summary>
    public static void DrawSphere(Vector3 center, float radius, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "sphere",
                GizmoShape.Of(color ?? DefaultColor),
                Center: GizmoShape.Of(center),
                Radius: radius
            )
        );

    /// <summary>A directional arrow from <paramref name="from"/> to <paramref name="to"/>.</summary>
    public static void DrawArrow(Vector3 from, Vector3 to, float headSize = 0.2f, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "arrow",
                GizmoShape.Of(color ?? DefaultColor),
                From: GizmoShape.Of(from),
                To: GizmoShape.Of(to),
                HeadSize: headSize
            )
        );

    /// <summary>A planar arc centered at <paramref name="center"/> sweeping <paramref name="angle"/> radians.</summary>
    public static void DrawArc(
        Vector3 center,
        Vector3 normal,
        Vector3 fromDir,
        float radius,
        float angle,
        Color? color = null
    ) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "arc",
                GizmoShape.Of(color ?? DefaultColor),
                Center: GizmoShape.Of(center),
                Radius: radius,
                Normal: GizmoShape.Of(NonZero(normal, nameof(normal))),
                FromDir: GizmoShape.Of(NonZero(fromDir, nameof(fromDir))),
                Angle: angle
            )
        );

    /// <summary>A capsule wireframe around <paramref name="center"/> turned by <paramref name="rotation"/>.</summary>
    public static void DrawCapsule(
        Vector3 center,
        Quaternion rotation,
        float radius,
        float height,
        Color? color = null
    ) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "capsule",
                GizmoShape.Of(color ?? DefaultColor),
                Center: GizmoShape.Of(center),
                Radius: radius,
                Rotation: GizmoShape.Of(NonZero(rotation, nameof(rotation))),
                Height: height
            )
        );

    /// <summary>A cylinder wireframe around <paramref name="center"/> turned by <paramref name="rotation"/>.</summary>
    public static void DrawCylinder(
        Vector3 center,
        Quaternion rotation,
        float radius,
        float height,
        Color? color = null
    ) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "cylinder",
                GizmoShape.Of(color ?? DefaultColor),
                Center: GizmoShape.Of(center),
                Radius: radius,
                Rotation: GizmoShape.Of(NonZero(rotation, nameof(rotation))),
                Height: height
            )
        );

    /// <summary>A cone from <paramref name="tip"/> expanding along <paramref name="direction"/>.</summary>
    public static void DrawCone(Vector3 tip, Vector3 direction, float radius, float height, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "cone",
                GizmoShape.Of(color ?? DefaultColor),
                Radius: radius,
                Height: height,
                Direction: GizmoShape.Of(NonZero(direction, nameof(direction))),
                Tip: GizmoShape.Of(tip)
            )
        );

    /// <summary>A connected sequence of world-space points, optionally closed.</summary>
    public static void DrawPolyline(IReadOnlyList<Vector3> points, bool closed = false, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "polyline",
                GizmoShape.Of(color ?? DefaultColor),
                Points: GizmoShape.Of(points),
                Closed: closed
            )
        );

    /// <summary>A 3D crosshair at <paramref name="center"/> with arm length <paramref name="size"/>.</summary>
    public static void DrawCross(Vector3 center, float size = 0.25f, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape("cross", GizmoShape.Of(color ?? DefaultColor), Center: GizmoShape.Of(center), Length: size)
        );

    /// <summary>An RGB coordinate triad at <paramref name="origin"/> turned by <paramref name="rotation"/>.</summary>
    public static void DrawAxes(Vector3 origin, Quaternion rotation, float length = 1.0f) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "axes",
                Color: null,
                Rotation: GizmoShape.Of(NonZero(rotation, nameof(rotation))),
                Origin: GizmoShape.Of(origin),
                Length: length
            )
        );

    /// <summary>A screen-sized marker of <paramref name="shape"/> at <paramref name="position"/>.</summary>
    public static void DrawMarker(
        Vector3 position,
        float sizePx = 8.0f,
        GizmoMarkerShape shape = GizmoMarkerShape.Dot,
        Color? color = null
    ) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "marker",
                GizmoShape.Of(color ?? DefaultColor),
                Position: GizmoShape.Of(position),
                SizePx: sizePx,
                Shape: MarkerShapeName(shape)
            )
        );

    /// <summary>A world-anchored text label at <paramref name="position"/>.</summary>
    public static void DrawLabel(Vector3 position, string text, Color? color = null) =>
        GizmoDrawers.Add(
            new GizmoShape(
                "label",
                GizmoShape.Of(color ?? DefaultColor),
                Position: GizmoShape.Of(position),
                Text: text ?? throw new ArgumentNullException(nameof(text))
            )
        );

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

    private static Quaternion NonZero(Quaternion rotation, string name) =>
        rotation == default ? throw new ArgumentException("A gizmo rotation must not be zero.", name) : rotation;
}
