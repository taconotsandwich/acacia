#nullable enable
using System.Numerics;
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Local 2D bone pose extending <see cref="NodePose2D"/> with X/Y shear angles in radians.
/// </summary>
public readonly record struct BonePose2D
{
    public BonePose2D(NodePose2D trs, Vector2 shear)
    {
        RuntimeReferenceGuards.RequireNodePose(trs, nameof(trs));
        AnimationGuards.RequireFinite(shear.X, nameof(shear));
        AnimationGuards.RequireFinite(shear.Y, nameof(shear));
        Trs = trs;
        Shear = shear;
    }

    public NodePose2D Trs { get; }

    public Vector2 Shear { get; }

    /// <summary>Identity local 2D bone pose.</summary>
    public static BonePose2D Identity => new(NodePose2D.Identity, Vector2.Zero);
}
