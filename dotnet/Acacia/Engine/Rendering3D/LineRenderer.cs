#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Renders a camera-facing ribbon mesh from a list of user-supplied points.
/// Supports width/color gradients, UV texture mapping, and corner smoothing.
/// </summary>
public sealed class LineRenderer : Renderer3D
{
    internal LineRenderer(Entity entity)
        : base(entity) { }

    /// <summary>Number of points in the line.</summary>
    public int PointCount
    {
        get
        {
            unsafe
            {
                int count;
                ThrowIfFailed(NativeMethods.acacia_line_renderer_get_point_count(Entity, (nint)(&count)));
                return count;
            }
        }
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "PointCount cannot be negative.");
            ThrowIfFailed(NativeMethods.acacia_line_renderer_set_point_count(Entity, value));
        }
    }

    /// <summary>All point positions in order.</summary>
    public unsafe IReadOnlyList<Vector3> Positions
    {
        get
        {
            int count;
            ThrowIfFailed(NativeMethods.acacia_line_renderer_get_positions(Entity, nint.Zero, 0, (nint)(&count)));
            if (count == 0)
                return Array.Empty<Vector3>();
            var buffer = new Vector3[count];
            int written;
            fixed (Vector3* ptr = buffer)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_line_renderer_get_positions(Entity, (nint)ptr, count, (nint)(&written))
                );
            }
            if (written != count)
                throw new InvalidOperationException(
                    NativeErrors.Describe(
                        "Native LineRenderer positions read returned unexpected count",
                        StatusCode.InternalError
                    )
                );
            for (int i = 0; i < buffer.Length; i++)
                RuntimeReferenceGuards.RequireFinite(buffer[i], $"positions[{i}]");
            return Array.AsReadOnly(buffer);
        }
    }

    /// <summary>Set the position of a single point by index.</summary>
    public void SetPosition(int index, Vector3 position)
    {
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Point index cannot be negative.");
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        ThrowIfFailed(
            NativeMethods.acacia_line_renderer_set_position(Entity, index, position.X, position.Y, position.Z)
        );
    }

    /// <summary>Get the position of a single point by index.</summary>
    public unsafe Vector3 GetPosition(int index)
    {
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Point index cannot be negative.");
        float x,
            y,
            z;
        ThrowIfFailed(
            NativeMethods.acacia_line_renderer_get_position(Entity, index, (nint)(&x), (nint)(&y), (nint)(&z))
        );
        var position = new Vector3(x, y, z);
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        return position;
    }

    /// <summary>Replace all points at once from a span of Vector3.</summary>
    public unsafe void SetPositions(ReadOnlySpan<Vector3> positions)
    {
        if (positions.IsEmpty)
        {
            ThrowIfFailed(NativeMethods.acacia_line_renderer_set_point_count(Entity, 0));
            return;
        }
        for (int i = 0; i < positions.Length; i++)
            RuntimeReferenceGuards.RequireFinite(positions[i], $"positions[{i}]");

        // Vector3 is 12 bytes (3 floats), compatible with the expected layout.
        fixed (Vector3* ptr = positions)
        {
            ThrowIfFailed(NativeMethods.acacia_line_renderer_set_positions(Entity, (nint)ptr, positions.Length));
        }
    }

    /// <summary>Width at the start of the line. Default 1.0.</summary>
    public float StartWidth
    {
        get
        {
            unsafe
            {
                float width;
                ThrowIfFailed(NativeMethods.acacia_line_renderer_get_start_width(Entity, (nint)(&width)));
                return width;
            }
        }
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "StartWidth");
            ThrowIfFailed(NativeMethods.acacia_line_renderer_set_start_width(Entity, value));
        }
    }

    /// <summary>Width at the end of the line. Default 1.0.</summary>
    public float EndWidth
    {
        get
        {
            unsafe
            {
                float width;
                ThrowIfFailed(NativeMethods.acacia_line_renderer_get_end_width(Entity, (nint)(&width)));
                return width;
            }
        }
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "EndWidth");
            ThrowIfFailed(NativeMethods.acacia_line_renderer_set_end_width(Entity, value));
        }
    }

    /// <summary>Color at the start of the line, in sRGB.</summary>
    public Color StartColor
    {
        get
        {
            unsafe
            {
                float r,
                    g,
                    b,
                    a;
                ThrowIfFailed(
                    NativeMethods.acacia_line_renderer_get_start_color(
                        Entity,
                        (nint)(&r),
                        (nint)(&g),
                        (nint)(&b),
                        (nint)(&a)
                    )
                );
                return new Color(r, g, b, a);
            }
        }
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_line_renderer_set_start_color(Entity, value.R, value.G, value.B, value.A)
            );
    }

    /// <summary>Color at the end of the line, in sRGB.</summary>
    public Color EndColor
    {
        get
        {
            unsafe
            {
                float r,
                    g,
                    b,
                    a;
                ThrowIfFailed(
                    NativeMethods.acacia_line_renderer_get_end_color(
                        Entity,
                        (nint)(&r),
                        (nint)(&g),
                        (nint)(&b),
                        (nint)(&a)
                    )
                );
                return new Color(r, g, b, a);
            }
        }
        set =>
            ThrowIfFailed(NativeMethods.acacia_line_renderer_set_end_color(Entity, value.R, value.G, value.B, value.A));
    }

    /// <summary>Number of smoothing subdivisions at corners. Default 0.</summary>
    public int CornerVertices
    {
        get
        {
            unsafe
            {
                int count;
                ThrowIfFailed(NativeMethods.acacia_line_renderer_get_corner_vertices(Entity, (nint)(&count)));
                return count;
            }
        }
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "CornerVertices cannot be negative.");
            ThrowIfFailed(NativeMethods.acacia_line_renderer_set_corner_vertices(Entity, value));
        }
    }

    /// <summary>Number of rounded end cap subdivisions. Default 0.</summary>
    public int EndCapVertices
    {
        get
        {
            unsafe
            {
                int count;
                ThrowIfFailed(NativeMethods.acacia_line_renderer_get_end_cap_vertices(Entity, (nint)(&count)));
                return count;
            }
        }
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "EndCapVertices cannot be negative.");
            ThrowIfFailed(NativeMethods.acacia_line_renderer_set_end_cap_vertices(Entity, value));
        }
    }

    /// <summary>If true, points are in world space; if false, in local space. Default true.</summary>
    public bool UseWorldSpace
    {
        get
        {
            unsafe
            {
                byte value;
                ThrowIfFailed(NativeMethods.acacia_line_renderer_get_use_world_space(Entity, (nint)(&value)));
                return ReadBoolByte(value, nameof(UseWorldSpace));
            }
        }
        set => ThrowIfFailed(NativeMethods.acacia_line_renderer_set_use_world_space(Entity, value ? (byte)1 : (byte)0));
    }

    /// <summary>How the ribbon is oriented relative to the camera.</summary>
    public LineAlignment Alignment
    {
        get
        {
            unsafe
            {
                int raw;
                ThrowIfFailed(NativeMethods.acacia_line_renderer_get_alignment(Entity, (nint)(&raw)));
                var alignment = (LineAlignment)raw;
                EnumGuards.ThrowIfUndefined(alignment, nameof(Alignment));
                return alignment;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_line_renderer_set_alignment(Entity, (int)value));
        }
    }

    /// <summary>How UV.x coordinates are computed along the ribbon.</summary>
    public TextureMode TextureMode
    {
        get
        {
            unsafe
            {
                int raw;
                ThrowIfFailed(NativeMethods.acacia_line_renderer_get_texture_mode(Entity, (nint)(&raw)));
                var mode = (TextureMode)raw;
                EnumGuards.ThrowIfUndefined(mode, nameof(TextureMode));
                return mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_line_renderer_set_texture_mode(Entity, (int)value));
        }
    }

    /// <summary>Whether the line loops so the last point connects back to the first. Default false.</summary>
    public bool LoopLine
    {
        get
        {
            unsafe
            {
                byte value;
                ThrowIfFailed(NativeMethods.acacia_line_renderer_get_loop_line(Entity, (nint)(&value)));
                return ReadBoolByte(value, nameof(LoopLine));
            }
        }
        set => ThrowIfFailed(NativeMethods.acacia_line_renderer_set_loop_line(Entity, value ? (byte)1 : (byte)0));
    }

    private static void RequireFiniteNonNegative(float value, string paramName, string propertyName)
    {
        if (!float.IsFinite(value) || value < 0.0f)
            throw new ArgumentOutOfRangeException(paramName, value, $"{propertyName} must be finite and non-negative.");
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native LineRenderer call failed", status));
    }

    private static bool ReadBoolByte(byte value, string propertyName) =>
        value switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(
                NativeErrors.Describe(
                    $"Native LineRenderer {propertyName} read returned invalid bool byte",
                    StatusCode.InternalError
                )
            ),
        };
}
