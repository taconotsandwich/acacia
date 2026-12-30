using System.Numerics;
using System.Text.Json;
using Acacia.Engine;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Authoring;

/// <summary>
/// A declarative interactive viewport handle emitted via <see cref="ToolDrawContext.Handle"/> inside
/// <see cref="EditorTool.OnDraw"/>.
/// <para>
/// Interaction rules enforced by the editor host:
/// <list type="bullet">
/// <item>Drag values come from the pre-drag start value and the current pointer, never from the value
/// declared last, so clamping or ignoring <see cref="ToolHandlePhase.Changed"/> produces no drift.</item>
/// <item>A handle under the pointer takes the pointer: <see cref="EditorTool.OnPointer"/> does not see
/// that press, its moves, or its release.</item>
/// <item>Two handles with the same <see cref="Id"/> in one draw are an error naming the id. Coordinates,
/// directions, rotations, radii, bounds, sizes, and colors must be finite.</item>
/// <item>An exception thrown in <see cref="EditorTool.OnHandle"/> undoes the drag and leaves the editor
/// usable for the next drag.</item>
/// <item>One completed drag with scene edits records one undo step named by <see cref="Label"/> (falling
/// back to the active tool's display name when null or blank); a click without a move leaves no undo
/// step, and a cancelled drag undoes its scene edits and leaves no undo step.</item>
/// <item>When <see cref="Snap"/> is true, drags follow the editor's <see cref="Viewports.SnapSettings"/>
/// (plus 2D pixel snapping in 2D views) and the same modifier behavior as the transform gizmo.</item>
/// <item>2D factories (<see cref="FreeMove2D"/>, <see cref="Radius2D"/>, <see cref="Bounds2D"/>,
/// <see cref="Button2D"/>) draw and interact in 2D views and are ignored in 3D views; 3D factories draw
/// and interact in 3D views and are ignored in 2D views.</item>
/// <item>Default colors, sizes, and hover/active styling come from the editor theme, matching the
/// transform gizmo.</item>
/// </list>
/// </para>
/// </summary>
public sealed class ToolHandle
{
    private readonly Action<Utf8JsonWriter> _writeSpec;

    private ToolHandle(ulong id, string? label, bool snap, Action<Utf8JsonWriter> writeSpec)
    {
        Id = id;
        Label = label;
        Snap = snap;
        _writeSpec = writeSpec;
    }

    /// <summary>Stable handle identifier unique within one <see cref="EditorTool.OnDraw"/> call.</summary>
    public ulong Id { get; }

    /// <summary>
    /// Undo step name recorded when a drag on this handle completes. When null or whitespace, the host
    /// falls back to the active tool's display name.
    /// </summary>
    public string? Label { get; }

    /// <summary>
    /// When true, drags snap according to the editor's <see cref="Viewports.SnapSettings"/> (and 2D
    /// pixel snapping in 2D views), matching the transform gizmo's modifier behavior.
    /// </summary>
    public bool Snap { get; }

    /// <summary>
    /// 3D translation triad handle (axes, planes, uniform center). Active in 3D views; ignored in 2D views.
    /// Delivers <see cref="ToolHandleValue.Position3D"/>.
    /// </summary>
    public static ToolHandle Position(
        ulong id,
        Vector3 position,
        Quaternion rotation,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(position, nameof(position));
        RequireNonZero(rotation, nameof(rotation));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "position");
            WriteVector3(writer, "position", position);
            WriteQuaternion(writer, "rotation", rotation);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 3D rotation triad handle (X/Y/Z rings and screen ring). Active in 3D views; ignored in 2D views.
    /// Delivers <see cref="ToolHandleValue.Rotation"/>.
    /// </summary>
    public static ToolHandle Rotation(
        ulong id,
        Vector3 position,
        Quaternion rotation,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(position, nameof(position));
        RequireNonZero(rotation, nameof(rotation));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "rotation");
            WriteVector3(writer, "position", position);
            WriteQuaternion(writer, "rotation", rotation);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 3D scale triad handle (X/Y/Z axes and uniform center cube). Active in 3D views; ignored in 2D views.
    /// Delivers <see cref="ToolHandleValue.Scale"/>.
    /// </summary>
    public static ToolHandle Scale(
        ulong id,
        Vector3 position,
        Quaternion rotation,
        Vector3 scale,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(position, nameof(position));
        RequireNonZero(rotation, nameof(rotation));
        RequireFinite(scale, nameof(scale));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "scale");
            WriteVector3(writer, "position", position);
            WriteQuaternion(writer, "rotation", rotation);
            WriteVector3(writer, "scale", scale);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 3D single-axis linear slider arrow. Active in 3D views; ignored in 2D views.
    /// Delivers <see cref="ToolHandleValue.Position3D"/>.
    /// </summary>
    public static ToolHandle AxisSlider(
        ulong id,
        Vector3 position,
        Vector3 direction,
        Color? color = null,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(position, nameof(position));
        RequireNonZero(direction, nameof(direction));
        RequireFinite(color, nameof(color));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "axisSlider");
            WriteVector3(writer, "position", position);
            WriteVector3(writer, "direction", direction);
            WriteOptionalColor(writer, color);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 2D free-move marker handle on the XY plane. Active in 2D views; ignored in 3D views.
    /// Delivers <see cref="ToolHandleValue.Position2D"/>.
    /// </summary>
    public static ToolHandle FreeMove2D(
        ulong id,
        Vector2 position,
        float sizePx = 10f,
        GizmoMarkerShape shape = GizmoMarkerShape.Diamond,
        Color? color = null,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(position, nameof(position));
        RequireNonNegative(sizePx, nameof(sizePx));
        RequireMarkerShape(shape);
        RequireFinite(color, nameof(color));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "freeMove2D");
            WriteVector2(writer, "position", position);
            writer.WriteNumber("sizePx", sizePx);
            writer.WriteString("shape", MarkerWireName(shape));
            WriteOptionalColor(writer, color);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 3D free-move marker handle on the camera-facing plane. Active in 3D views; ignored in 2D views.
    /// Delivers <see cref="ToolHandleValue.Position3D"/>.
    /// </summary>
    public static ToolHandle FreeMove3D(
        ulong id,
        Vector3 position,
        float sizePx = 10f,
        GizmoMarkerShape shape = GizmoMarkerShape.Diamond,
        Color? color = null,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(position, nameof(position));
        RequireNonNegative(sizePx, nameof(sizePx));
        RequireMarkerShape(shape);
        RequireFinite(color, nameof(color));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "freeMove3D");
            WriteVector3(writer, "position", position);
            writer.WriteNumber("sizePx", sizePx);
            writer.WriteString("shape", MarkerWireName(shape));
            WriteOptionalColor(writer, color);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 2D radial distance handle. Active in 2D views; ignored in 3D views.
    /// Delivers <see cref="ToolHandleValue.Scalar"/>.
    /// </summary>
    public static ToolHandle Radius2D(
        ulong id,
        Vector2 center,
        float radius,
        Color? color = null,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(center, nameof(center));
        RequireNonNegative(radius, nameof(radius));
        RequireFinite(color, nameof(color));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "radius2D");
            WriteVector2(writer, "center", center);
            writer.WriteNumber("radius", radius);
            WriteOptionalColor(writer, color);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 3D spherical radius handle along <paramref name="axis"/>. Active in 3D views; ignored in 2D views.
    /// Delivers <see cref="ToolHandleValue.Scalar"/>.
    /// </summary>
    public static ToolHandle Radius3D(
        ulong id,
        Vector3 center,
        float radius,
        Vector3 axis,
        Color? color = null,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(center, nameof(center));
        RequireNonNegative(radius, nameof(radius));
        RequireNonZero(axis, nameof(axis));
        RequireFinite(color, nameof(color));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "radius3D");
            WriteVector3(writer, "center", center);
            writer.WriteNumber("radius", radius);
            WriteVector3(writer, "axis", axis);
            WriteOptionalColor(writer, color);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 3D single-axis rotation disc handle. Active in 3D views; ignored in 2D views.
    /// Delivers <see cref="ToolHandleValue.Rotation"/>.
    /// </summary>
    public static ToolHandle RotationDisc(
        ulong id,
        Vector3 center,
        Vector3 axis,
        Quaternion rotation,
        Color? color = null,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(center, nameof(center));
        RequireNonZero(axis, nameof(axis));
        RequireNonZero(rotation, nameof(rotation));
        RequireFinite(color, nameof(color));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "rotationDisc");
            WriteVector3(writer, "center", center);
            WriteVector3(writer, "axis", axis);
            WriteQuaternion(writer, "rotation", rotation);
            WriteOptionalColor(writer, color);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 2D axis-aligned bounds rectangle handle with 4 edge midpoints. Active in 2D views; ignored in 3D views.
    /// Delivers <see cref="ToolHandleValue.Bounds2D"/>.
    /// </summary>
    public static ToolHandle Bounds2D(
        ulong id,
        Rect bounds,
        Color? color = null,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(bounds.Min, nameof(bounds));
        RequireFinite(bounds.Max, nameof(bounds));
        if (bounds.Min.X > bounds.Max.X || bounds.Min.Y > bounds.Max.Y)
        {
            throw new ArgumentException("Bounds2D min must not exceed max.", nameof(bounds));
        }

        RequireFinite(color, nameof(color));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "bounds2D");
            WriteVector2(writer, "min", bounds.Min);
            WriteVector2(writer, "max", bounds.Max);
            WriteOptionalColor(writer, color);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 3D axis-aligned bounding box handle with 6 face midpoints. Active in 3D views; ignored in 2D views.
    /// Delivers <see cref="ToolHandleValue.Bounds3D"/>.
    /// </summary>
    public static ToolHandle Bounds3D(
        ulong id,
        Aabb3D bounds,
        Color? color = null,
        string? label = null,
        bool snap = true
    )
    {
        RequireFinite(bounds.Min, nameof(bounds));
        RequireFinite(bounds.Max, nameof(bounds));
        if (bounds.Min.X > bounds.Max.X || bounds.Min.Y > bounds.Max.Y || bounds.Min.Z > bounds.Max.Z)
        {
            throw new ArgumentException("Bounds3D min must not exceed max.", nameof(bounds));
        }

        RequireFinite(color, nameof(color));
        return new ToolHandle(id, label, snap, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "bounds3D");
            WriteVector3(writer, "min", bounds.Min);
            WriteVector3(writer, "max", bounds.Max);
            WriteOptionalColor(writer, color);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 2D clickable marker button. Fires <see cref="ToolHandlePhase.Clicked"/> with
    /// <see cref="ToolHandleValue.Button"/> when pressed and released inside its hit area.
    /// Active in 2D views; ignored in 3D views.
    /// </summary>
    public static ToolHandle Button2D(
        ulong id,
        Vector2 position,
        float sizePx = 12f,
        GizmoMarkerShape shape = GizmoMarkerShape.Dot,
        Color? color = null,
        string? label = null
    )
    {
        RequireFinite(position, nameof(position));
        RequireNonNegative(sizePx, nameof(sizePx));
        RequireMarkerShape(shape);
        RequireFinite(color, nameof(color));
        return new ToolHandle(id, label, snap: false, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "button2D");
            WriteVector2(writer, "position", position);
            writer.WriteNumber("sizePx", sizePx);
            writer.WriteString("shape", MarkerWireName(shape));
            WriteOptionalColor(writer, color);
            writer.WriteEndObject();
        });
    }

    /// <summary>
    /// 3D clickable marker button. Fires <see cref="ToolHandlePhase.Clicked"/> with
    /// <see cref="ToolHandleValue.Button"/> when pressed and released inside its hit area.
    /// Active in 3D views; ignored in 2D views.
    /// </summary>
    public static ToolHandle Button3D(
        ulong id,
        Vector3 position,
        float sizePx = 12f,
        GizmoMarkerShape shape = GizmoMarkerShape.Dot,
        Color? color = null,
        string? label = null
    )
    {
        RequireFinite(position, nameof(position));
        RequireNonNegative(sizePx, nameof(sizePx));
        RequireMarkerShape(shape);
        RequireFinite(color, nameof(color));
        return new ToolHandle(id, label, snap: false, writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("kind", "button3D");
            WriteVector3(writer, "position", position);
            writer.WriteNumber("sizePx", sizePx);
            writer.WriteString("shape", MarkerWireName(shape));
            WriteOptionalColor(writer, color);
            writer.WriteEndObject();
        });
    }

    internal void WriteTo(Utf8JsonWriter writer)
    {
        writer.WriteStartObject();
        writer.WriteNumber("id", Id);
        if (Label is not null)
        {
            writer.WriteString("label", Label);
        }

        writer.WriteBoolean("snap", Snap);
        writer.WritePropertyName("spec");
        _writeSpec(writer);
        writer.WriteEndObject();
    }

    private static string MarkerWireName(GizmoMarkerShape shape) =>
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

    private static void RequireMarkerShape(GizmoMarkerShape shape)
    {
        if (!EnumGuards.IsDefined(shape))
        {
            throw new ArgumentOutOfRangeException(nameof(shape), shape, "Unknown gizmo marker shape.");
        }
    }

    private static void RequireFinite(Vector2 value, string paramName)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y))
        {
            throw new ArgumentException("Tool handle coordinates must be finite.", paramName);
        }
    }

    private static void RequireFinite(Vector3 value, string paramName)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
        {
            throw new ArgumentException("Tool handle coordinates must be finite.", paramName);
        }
    }

    private static void RequireNonZero(Vector3 value, string paramName)
    {
        RequireFinite(value, paramName);
        if (value == Vector3.Zero)
        {
            throw new ArgumentException("Tool handle direction or axis must not be zero.", paramName);
        }
    }

    private static void RequireNonZero(Quaternion value, string paramName)
    {
        if (
            !float.IsFinite(value.X)
            || !float.IsFinite(value.Y)
            || !float.IsFinite(value.Z)
            || !float.IsFinite(value.W)
        )
        {
            throw new ArgumentException("Tool handle rotation must be finite.", paramName);
        }

        if (value.LengthSquared() == 0f)
        {
            throw new ArgumentException("Tool handle rotation must not be zero.", paramName);
        }
    }

    private static void RequireNonNegative(float value, string paramName)
    {
        if (!float.IsFinite(value) || value < 0f)
        {
            throw new ArgumentOutOfRangeException(
                paramName,
                "Tool handle sizes and radii must be finite and non-negative."
            );
        }
    }

    private static void RequireFinite(Color? color, string paramName)
    {
        if (color is not { } value)
        {
            return;
        }

        if (
            !float.IsFinite(value.R)
            || !float.IsFinite(value.G)
            || !float.IsFinite(value.B)
            || !float.IsFinite(value.A)
        )
        {
            throw new ArgumentException("Tool handle color must be finite.", paramName);
        }
    }

    private static void WriteVector2(Utf8JsonWriter writer, string name, Vector2 value)
    {
        writer.WriteStartArray(name);
        writer.WriteNumberValue(value.X);
        writer.WriteNumberValue(value.Y);
        writer.WriteEndArray();
    }

    private static void WriteVector3(Utf8JsonWriter writer, string name, Vector3 value)
    {
        writer.WriteStartArray(name);
        writer.WriteNumberValue(value.X);
        writer.WriteNumberValue(value.Y);
        writer.WriteNumberValue(value.Z);
        writer.WriteEndArray();
    }

    private static void WriteQuaternion(Utf8JsonWriter writer, string name, Quaternion value)
    {
        writer.WriteStartArray(name);
        writer.WriteNumberValue(value.X);
        writer.WriteNumberValue(value.Y);
        writer.WriteNumberValue(value.Z);
        writer.WriteNumberValue(value.W);
        writer.WriteEndArray();
    }

    private static void WriteOptionalColor(Utf8JsonWriter writer, Color? color)
    {
        if (color is not { } value)
        {
            return;
        }

        writer.WriteStartArray("color");
        writer.WriteNumberValue(value.R);
        writer.WriteNumberValue(value.G);
        writer.WriteNumberValue(value.B);
        writer.WriteNumberValue(value.A);
        writer.WriteEndArray();
    }
}
