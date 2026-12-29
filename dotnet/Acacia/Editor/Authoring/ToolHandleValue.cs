using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Authoring;

/// <summary>
/// Value carried by a <see cref="ToolHandleEvent"/>.
/// During a drag, values are computed strictly from the value at drag start and the current pointer,
/// never from the last-declared handle value, so a tool that clamps or ignores updates gets no drift.
/// </summary>
public abstract record ToolHandleValue
{
    private protected ToolHandleValue() { }

    /// <summary>2D world position from <see cref="ToolHandle.FreeMove2D"/>.</summary>
    public sealed record Position2D(Vector2 Value) : ToolHandleValue;

    /// <summary>
    /// 3D world position from <see cref="ToolHandle.Position"/>, <see cref="ToolHandle.AxisSlider"/>,
    /// or <see cref="ToolHandle.FreeMove3D"/>.
    /// </summary>
    public sealed record Position3D(Vector3 Value) : ToolHandleValue;

    /// <summary>
    /// 3D world rotation from <see cref="ToolHandle.Rotation"/> or <see cref="ToolHandle.RotationDisc"/>.
    /// </summary>
    public sealed record Rotation(Quaternion Value) : ToolHandleValue;

    /// <summary>3D scale vector from <see cref="ToolHandle.Scale"/>.</summary>
    public sealed record Scale(Vector3 Value) : ToolHandleValue;

    /// <summary>Scalar radius from <see cref="ToolHandle.Radius2D"/> or <see cref="ToolHandle.Radius3D"/>.</summary>
    public sealed record Scalar(float Value) : ToolHandleValue;

    /// <summary>2D bounds rectangle from <see cref="ToolHandle.Bounds2D"/>.</summary>
    public sealed record Bounds2D(Rect Value) : ToolHandleValue;

    /// <summary>3D axis-aligned bounding box from <see cref="ToolHandle.Bounds3D"/>.</summary>
    public sealed record Bounds3D(Aabb3D Value) : ToolHandleValue;

    /// <summary>Click payload from <see cref="ToolHandle.Button2D"/> or <see cref="ToolHandle.Button3D"/>.</summary>
    public sealed record Button : ToolHandleValue;
}
