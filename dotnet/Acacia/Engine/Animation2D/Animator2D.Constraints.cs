#nullable enable
using System.Numerics;
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

public sealed partial class Animator2D
{
    /// <summary>Set a persistent IK constraint mix, softness, and bend direction override.</summary>
    public void SetIKMix(IKConstraintIndex constraint, float mix, float softness = 0f, sbyte bendDirection = 1)
    {
        RequireUnitWeight(mix, nameof(mix));
        AnimationGuards.RequireFinite(softness, nameof(softness));
        AnimationGuards.RequireNonNegative(softness, nameof(softness));
        if (bendDirection != -1 && bendDirection != 1)
            throw new ArgumentOutOfRangeException(
                nameof(bendDirection),
                bendDirection,
                "IK bend direction must be -1 or 1."
            );
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_ik_mix(Entity, constraint.Value, mix, softness, bendDirection),
            "Animator2D IK mix write failed"
        );
    }

    /// <summary>Clear the persistent IK constraint override.</summary>
    public void ClearIKOverride(IKConstraintIndex constraint) =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_ik_override(Entity, constraint.Value),
            "Animator2D clear IK override failed"
        );

    /// <summary>Set a persistent transform constraint mix override.</summary>
    public unsafe void SetTransformConstraintMix(
        TransformConstraintIndex constraint,
        float rotateMix,
        Vector2 translateMix,
        Vector2 scaleMix,
        float shearYMix
    )
    {
        RequireUnitWeight(rotateMix, nameof(rotateMix));
        RequireUnitWeight(translateMix.X, nameof(translateMix));
        RequireUnitWeight(translateMix.Y, nameof(translateMix));
        RequireUnitWeight(scaleMix.X, nameof(scaleMix));
        RequireUnitWeight(scaleMix.Y, nameof(scaleMix));
        RequireUnitWeight(shearYMix, nameof(shearYMix));
        var tr = new Vec2 { X = translateMix.X, Y = translateMix.Y };
        var sc = new Vec2 { X = scaleMix.X, Y = scaleMix.Y };
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_transform_constraint_mix(
                Entity,
                constraint.Value,
                rotateMix,
                (IntPtr)(&tr),
                (IntPtr)(&sc),
                shearYMix
            ),
            "Animator2D transform constraint mix write failed"
        );
    }

    /// <summary>Clear the persistent transform constraint override.</summary>
    public void ClearTransformConstraintOverride(TransformConstraintIndex constraint) =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_transform_constraint_override(Entity, constraint.Value),
            "Animator2D clear transform constraint override failed"
        );

    /// <summary>Set a persistent path constraint position and spacing override.</summary>
    public void SetPathConstraintPosition(PathConstraintIndex constraint, float position, float spacing)
    {
        AnimationGuards.RequireFinite(position, nameof(position));
        AnimationGuards.RequireFinite(spacing, nameof(spacing));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_path_constraint_position(Entity, constraint.Value, position, spacing),
            "Animator2D path constraint position write failed"
        );
    }

    /// <summary>Set a persistent path constraint rotate and translate mix override.</summary>
    public unsafe void SetPathConstraintMix(PathConstraintIndex constraint, float rotateMix, Vector2 translateMix)
    {
        RequireUnitWeight(rotateMix, nameof(rotateMix));
        RequireUnitWeight(translateMix.X, nameof(translateMix));
        RequireUnitWeight(translateMix.Y, nameof(translateMix));
        var tr = new Vec2 { X = translateMix.X, Y = translateMix.Y };
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_path_constraint_mix(Entity, constraint.Value, rotateMix, (IntPtr)(&tr)),
            "Animator2D path constraint mix write failed"
        );
    }

    /// <summary>Clear the persistent path constraint override.</summary>
    public void ClearPathConstraintOverride(PathConstraintIndex constraint) =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_path_constraint_override(Entity, constraint.Value),
            "Animator2D clear path constraint override failed"
        );

    /// <summary>Set a persistent physics constraint mix override.</summary>
    public void SetPhysicsConstraintMix(PhysicsConstraintIndex constraint, float mix)
    {
        RequireUnitWeight(mix, nameof(mix));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_physics_constraint_mix(Entity, constraint.Value, mix),
            "Animator2D physics constraint mix write failed"
        );
    }

    /// <summary>Clear the persistent physics constraint override.</summary>
    public void ClearPhysicsConstraintOverride(PhysicsConstraintIndex constraint) =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_physics_constraint_override(Entity, constraint.Value),
            "Animator2D clear physics constraint override failed"
        );

    /// <summary>Apply a world-space translation impulse to all Spine 4.2 physics constraints.</summary>
    public unsafe void PhysicsTranslate(Vector2 delta)
    {
        RuntimeReferenceGuards.RequireFinite(delta, nameof(delta));
        var raw = new Vec2 { X = delta.X, Y = delta.Y };
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_physics_translate(Entity, (IntPtr)(&raw)),
            "Animator2D physics translate failed"
        );
    }

    /// <summary>Apply a world-space rotation impulse around <paramref name="origin"/> to physics constraints.</summary>
    public unsafe void PhysicsRotate(Vector2 origin, float radians)
    {
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        AnimationGuards.RequireFinite(radians, nameof(radians));
        var raw = new Vec2 { X = origin.X, Y = origin.Y };
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_physics_rotate(Entity, (IntPtr)(&raw), radians),
            "Animator2D physics rotate failed"
        );
    }

    /// <summary>Reset Spine 4.2 physics constraint spring state.</summary>
    public void ResetPhysics() =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_reset_physics(Entity),
            "Animator2D reset physics failed"
        );
}
