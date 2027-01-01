#nullable enable
using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

public sealed partial class CharacterController3D : Component3D
{
    internal CharacterController3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    /// <summary>Queue a character movement. The actual movement is resolved by the engine
    /// during the Update phase with slide, step, and ground detection logic.</summary>
    public void MoveBy(Vector3 motion)
    {
        motion = PhysicsGuards.RequireFinite(motion, nameof(motion));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_character_controller3d_move_by(Entity, motion.X, motion.Y, motion.Z),
            "Failed to move CharacterController3D",
            CharacterControllerException.From
        );
    }

    /// <summary>Whether the character is currently standing on ground.</summary>
    [HideInInspector]
    public bool IsGrounded =>
        PhysicsGuards.ReadNativeBool(
            Entity,
            NativeMethods.acacia_character_controller3d_get_is_grounded,
            "Failed to read CharacterController3D.IsGrounded",
            nameof(IsGrounded),
            CharacterControllerException.From
        );

    /// <summary>The normal of the ground surface the character is standing on.</summary>
    [HideInInspector]
    public Vector3 GroundNormal =>
        PhysicsGuards.ReadNativeVector3(
            Entity,
            NativeMethods.acacia_character_controller3d_get_ground_normal,
            "Failed to read CharacterController3D.GroundNormal",
            nameof(GroundNormal),
            CharacterControllerException.From
        );

    /// <summary>The displacement of the character from the last move resolution.</summary>
    [HideInInspector]
    public Vector3 Velocity =>
        PhysicsGuards.ReadNativeVector3(
            Entity,
            NativeMethods.acacia_character_controller3d_get_velocity,
            "Failed to read CharacterController3D.Velocity",
            nameof(Velocity),
            CharacterControllerException.From
        );

    /// <summary>How close the character can get to colliders before being pushed back.</summary>
    [Range(0.001f, 0.1f)]
    public float SkinWidth
    {
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_character_controller3d_set_skin_width(Entity, value),
                "Failed to set CharacterController3D.SkinWidth",
                CharacterControllerException.From
            );
        }
    }

    /// <summary>Maximum slope angle (in radians) the character can walk up.</summary>
    [Range(0f, 1.5708f)]
    public float SlopeLimit
    {
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_character_controller3d_set_slope_limit(Entity, value),
                "Failed to set CharacterController3D.SlopeLimit",
                CharacterControllerException.From
            );
        }
    }

    /// <summary>Maximum height of obstacles the character can step over.</summary>
    [Range(0f, 1f)]
    public float StepHeight
    {
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_character_controller3d_set_step_height(Entity, value),
                "Failed to set CharacterController3D.StepHeight",
                CharacterControllerException.From
            );
        }
    }
}
