#nullable enable
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Renders a fading trail behind a moving entity. Trail points are automatically
/// recorded as the entity moves and evicted after a configurable lifetime.
/// </summary>
public sealed class TrailRenderer : Renderer3D
{
    internal TrailRenderer(Entity entity)
        : base(entity) { }

    /// <summary>Duration in seconds that each trail point persists. Default 5.0.</summary>
    public float Time
    {
        get
        {
            unsafe
            {
                float time;
                ThrowIfFailed(NativeMethods.acacia_trail_renderer_get_time(Entity, (nint)(&time)));
                return time;
            }
        }
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "Time");
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_time(Entity, value));
        }
    }

    /// <summary>Minimum world-space distance before a new point is recorded. Default 0.1.</summary>
    public float MinVertexDistance
    {
        get
        {
            unsafe
            {
                float distance;
                ThrowIfFailed(NativeMethods.acacia_trail_renderer_get_min_vertex_distance(Entity, (nint)(&distance)));
                return distance;
            }
        }
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "MinVertexDistance");
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_min_vertex_distance(Entity, value));
        }
    }

    /// <summary>Width at the newest end of the trail. Default 1.0.</summary>
    public float StartWidth
    {
        get
        {
            unsafe
            {
                float width;
                ThrowIfFailed(NativeMethods.acacia_trail_renderer_get_start_width(Entity, (nint)(&width)));
                return width;
            }
        }
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "StartWidth");
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_start_width(Entity, value));
        }
    }

    /// <summary>Width at the oldest (fading) end of the trail. Default 1.0.</summary>
    public float EndWidth
    {
        get
        {
            unsafe
            {
                float width;
                ThrowIfFailed(NativeMethods.acacia_trail_renderer_get_end_width(Entity, (nint)(&width)));
                return width;
            }
        }
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "EndWidth");
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_end_width(Entity, value));
        }
    }

    /// <summary>Color at the newest end of the trail, in sRGB.</summary>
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
                    NativeMethods.acacia_trail_renderer_get_start_color(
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
                NativeMethods.acacia_trail_renderer_set_start_color(Entity, value.R, value.G, value.B, value.A)
            );
    }

    /// <summary>Color at the oldest end of the trail, in sRGB.</summary>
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
                    NativeMethods.acacia_trail_renderer_get_end_color(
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
                NativeMethods.acacia_trail_renderer_set_end_color(Entity, value.R, value.G, value.B, value.A)
            );
    }

    /// <summary>Number of smoothing subdivisions at corners. Default 0.</summary>
    public int CornerVertices
    {
        get
        {
            unsafe
            {
                int count;
                ThrowIfFailed(NativeMethods.acacia_trail_renderer_get_corner_vertices(Entity, (nint)(&count)));
                return count;
            }
        }
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "CornerVertices cannot be negative.");
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_corner_vertices(Entity, value));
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
                ThrowIfFailed(NativeMethods.acacia_trail_renderer_get_end_cap_vertices(Entity, (nint)(&count)));
                return count;
            }
        }
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "EndCapVertices cannot be negative.");
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_end_cap_vertices(Entity, value));
        }
    }

    /// <summary>How the trail ribbon is oriented relative to the camera.</summary>
    public LineAlignment Alignment
    {
        get
        {
            unsafe
            {
                int raw;
                ThrowIfFailed(NativeMethods.acacia_trail_renderer_get_alignment(Entity, (nint)(&raw)));
                var alignment = (LineAlignment)raw;
                EnumGuards.ThrowIfUndefined(alignment, nameof(Alignment));
                return alignment;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_alignment(Entity, (int)value));
        }
    }

    /// <summary>How UV.x coordinates are computed along the trail.</summary>
    public TextureMode TextureMode
    {
        get
        {
            unsafe
            {
                int raw;
                ThrowIfFailed(NativeMethods.acacia_trail_renderer_get_texture_mode(Entity, (nint)(&raw)));
                var mode = (TextureMode)raw;
                EnumGuards.ThrowIfUndefined(mode, nameof(TextureMode));
                return mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_texture_mode(Entity, (int)value));
        }
    }

    /// <summary>If true, destroy the entity when the trail fully fades and emission stops. Default false.</summary>
    public bool Autodestruct
    {
        get
        {
            unsafe
            {
                byte value;
                ThrowIfFailed(NativeMethods.acacia_trail_renderer_get_autodestruct(Entity, (nint)(&value)));
                return ReadBoolByte(value, nameof(Autodestruct));
            }
        }
        set => ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_autodestruct(Entity, value ? (byte)1 : (byte)0));
    }

    /// <summary>Whether new trail points are recorded. Default true.</summary>
    public bool Emitting
    {
        get
        {
            unsafe
            {
                byte value;
                ThrowIfFailed(NativeMethods.acacia_trail_renderer_get_emitting(Entity, (nint)(&value)));
                return ReadBoolByte(value, nameof(Emitting));
            }
        }
        set => ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_emitting(Entity, value ? (byte)1 : (byte)0));
    }

    /// <summary>Remove all recorded points from the trail.</summary>
    public void Clear() => ThrowIfFailed(NativeMethods.acacia_trail_renderer_clear(Entity));

    private static void RequireFiniteNonNegative(float value, string paramName, string propertyName)
    {
        if (!float.IsFinite(value) || value < 0.0f)
            throw new ArgumentOutOfRangeException(paramName, value, $"{propertyName} must be finite and non-negative.");
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native TrailRenderer call failed", status));
    }

    private static bool ReadBoolByte(byte value, string propertyName) =>
        value switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(
                NativeErrors.Describe(
                    $"Native TrailRenderer {propertyName} read returned invalid bool byte",
                    StatusCode.InternalError
                )
            ),
        };
}
