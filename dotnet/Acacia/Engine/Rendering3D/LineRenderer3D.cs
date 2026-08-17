#nullable enable
using System;
using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Renders a camera-facing ribbon mesh from a list of user-supplied points.
/// Supports width/color gradients, UV texture mapping, and corner smoothing.
/// </summary>
public sealed class LineRenderer3D : Renderer3D
{
    internal LineRenderer3D(EntityRef entity) : base(entity) { }

    /// <summary>Whether this line renderer emits draw commands.</summary>
    public override bool Enabled
    {
        get
        {
            unsafe
            {
                byte enabled;
                ThrowIfFailed(NativeMethods.acacia_line_renderer3d_get_enabled(Entity.Inner, (nint)(&enabled)));
                return ReadBoolByte(enabled, nameof(Enabled));
            }
        }
        set => ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_enabled(Entity.Inner, value ? (byte)1 : (byte)0));
    }

    /// <summary>Number of points in the line.</summary>
    public int PointCount
    {
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "PointCount cannot be negative.");
            ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_point_count(Entity.Inner, value));
        }
    }

    /// <summary>Set the position of a single point by index.</summary>
    public void SetPosition(int index, Vector3 position)
    {
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Point index cannot be negative.");
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_position(Entity.Inner, index, position.X, position.Y, position.Z));
    }

    /// <summary>Get the position of a single point by index.</summary>
    public unsafe Vector3 GetPosition(int index)
    {
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Point index cannot be negative.");
        float x, y, z;
        ThrowIfFailed(NativeMethods.acacia_line_renderer3d_get_position(Entity.Inner, index, (nint)(&x), (nint)(&y), (nint)(&z)));
        var position = new Vector3(x, y, z);
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        return position;
    }

    /// <summary>Replace all points at once from a span of Vector3.</summary>
    public unsafe void SetPositions(ReadOnlySpan<Vector3> positions)
    {
        if (positions.IsEmpty)
        {
            ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_point_count(Entity.Inner, 0));
            return;
        }
        for (int i = 0; i < positions.Length; i++)
            RuntimeReferenceGuards.RequireFinite(positions[i], $"positions[{i}]");

        // Vector3 is 12 bytes (3 floats), compatible with the expected layout.
        fixed (Vector3* ptr = positions)
        {
            ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_positions(Entity.Inner, (nint)ptr, positions.Length));
        }
    }

    /// <summary>Width at the start of the line. Default 1.0.</summary>
    public float StartWidth
    {
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "StartWidth");
            ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_start_width(Entity.Inner, value));
        }
    }

    /// <summary>Width at the end of the line. Default 1.0.</summary>
    public float EndWidth
    {
        set
        {
            RequireFiniteNonNegative(value, nameof(value), "EndWidth");
            ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_end_width(Entity.Inner, value));
        }
    }

    /// <summary>Set the RGBA color at the start of the line.</summary>
    public Color StartColor
    {
        set => ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_start_color(Entity.Inner, value.R, value.G, value.B, value.A));
    }

    /// <summary>Set the RGBA color at the end of the line.</summary>
    public Color EndColor
    {
        set => ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_end_color(Entity.Inner, value.R, value.G, value.B, value.A));
    }

    /// <summary>Number of smoothing subdivisions at corners. Default 0.</summary>
    public int CornerVertices
    {
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "CornerVertices cannot be negative.");
            ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_corner_vertices(Entity.Inner, value));
        }
    }

    /// <summary>Number of rounded end cap subdivisions. Default 0.</summary>
    public int EndCapVertices
    {
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "EndCapVertices cannot be negative.");
            ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_end_cap_vertices(Entity.Inner, value));
        }
    }

    /// <summary>If true, points are in world space; if false, in local space. Default true.</summary>
    public bool UseWorldSpace
    {
        set => ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_use_world_space(Entity.Inner, value ? (byte)1 : (byte)0));
    }

    /// <summary>How the ribbon is oriented relative to the camera.</summary>
    public LineAlignment Alignment
    {
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_alignment(Entity.Inner, (int)value));
        }
    }

    /// <summary>How UV.x coordinates are computed along the ribbon.</summary>
    public TextureMode TextureMode
    {
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_line_renderer3d_set_texture_mode(Entity.Inner, (int)value));
        }
    }

    private static void RequireFiniteNonNegative(float value, string paramName, string propertyName)
    {
        if (!float.IsFinite(value) || value < 0.0f)
            throw new ArgumentOutOfRangeException(paramName, value, $"{propertyName} must be finite and non-negative.");
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native LineRenderer3D call failed", status));
    }

    private static bool ReadBoolByte(byte value, string propertyName) => value switch
    {
        0 => false,
        1 => true,
        _ => throw new InvalidOperationException(
            NativeErrors.Describe($"Native LineRenderer3D {propertyName} read returned invalid bool byte", StatusCode.InternalError)),
    };
}

/// <summary>Controls how the ribbon mesh is oriented relative to the camera.</summary>
public enum LineAlignment : int
{
    /// <summary>Ribbon always faces the camera (billboard). Default.</summary>
    View = 0,
    /// <summary>Ribbon aligned to the entity's local Z axis.</summary>
    TransformZ = 1,
}

/// <summary>Controls how UV.x coordinates are computed along the ribbon length.</summary>
public enum TextureMode : int
{
    /// <summary>UV.x stretches 0..1 across the entire line length.</summary>
    Stretch = 0,
    /// <summary>UV.x tiles based on world-space distance.</summary>
    Tile = 1,
    /// <summary>UV.x spans 0..1 within each segment.</summary>
    DistributePerSegment = 2,
}
