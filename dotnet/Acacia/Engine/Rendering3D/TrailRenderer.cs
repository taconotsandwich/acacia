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
    internal TrailRenderer(EntityRef entity)
        : base(entity) { }

    /// <summary>Duration in seconds that each trail point persists. Default 5.0.</summary>
    public float Time
    {
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "Time");
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_time(Entity.Inner, value));
        }
    }

    /// <summary>Minimum world-space distance before a new point is recorded. Default 0.1.</summary>
    public float MinVertexDistance
    {
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "MinVertexDistance");
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_min_vertex_distance(Entity.Inner, value));
        }
    }

    /// <summary>Width at the newest end of the trail. Default 1.0.</summary>
    public float StartWidth
    {
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "StartWidth");
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_start_width(Entity.Inner, value));
        }
    }

    /// <summary>Width at the oldest (fading) end of the trail. Default 1.0.</summary>
    public float EndWidth
    {
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "EndWidth");
            ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_end_width(Entity.Inner, value));
        }
    }

    /// <summary>Set the RGBA color at the newest end of the trail.</summary>
    public Color StartColor
    {
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_trail_renderer_set_start_color(Entity.Inner, value.R, value.G, value.B, value.A)
            );
    }

    /// <summary>Set the RGBA color at the oldest end of the trail.</summary>
    public Color EndColor
    {
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_trail_renderer_set_end_color(Entity.Inner, value.R, value.G, value.B, value.A)
            );
    }

    /// <summary>If true, destroy the entity when the trail fully fades and emission stops. Default false.</summary>
    public bool Autodestruct
    {
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_trail_renderer_set_autodestruct(Entity.Inner, value ? (byte)1 : (byte)0)
            );
    }

    /// <summary>Whether new trail points are recorded. Default true.</summary>
    public bool Emitting
    {
        set => ThrowIfFailed(NativeMethods.acacia_trail_renderer_set_emitting(Entity.Inner, value ? (byte)1 : (byte)0));
    }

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
