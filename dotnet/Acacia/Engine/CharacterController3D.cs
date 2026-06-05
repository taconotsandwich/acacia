#nullable enable
using System.Numerics;

namespace Acacia.Engine;

public sealed partial class CharacterController3D : Component3D
{
    internal CharacterController3D(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>Queue a character movement. The actual movement is resolved by the engine
    /// during the Update phase with slide, step, and ground detection logic.</summary>
    public void Move(Vector3 motion)
    {
        motion = PhysicsGuards.RequireFinite(motion, nameof(motion));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_character_controller3d_move(Entity.Inner, motion.X, motion.Y, motion.Z),
            "Failed to move CharacterController3D");
    }

    /// <summary>Whether the character is currently standing on ground.</summary>
    [HideInInspector]
    public bool IsGrounded
    {
        get
        {
            unsafe
            {
                byte val;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_character_controller3d_get_is_grounded(Entity.Inner, (nint)(&val)),
                    "Failed to read CharacterController3D.IsGrounded");
                return PhysicsGuards.ReadBoolByte(val, nameof(IsGrounded));
            }
        }
    }

    /// <summary>The normal of the ground surface the character is standing on.</summary>
    [HideInInspector]
    public Vector3 GroundNormal
    {
        get
        {
            unsafe
            {
                Vec3 v;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_character_controller3d_get_ground_normal(Entity.Inner, (nint)(&v)),
                    "Failed to read CharacterController3D.GroundNormal");
                var normal = new Vector3(v.X, v.Y, v.Z);
                return PhysicsGuards.RequireFinite(normal, nameof(GroundNormal));
            }
        }
    }

    /// <summary>The displacement of the character from the last move resolution.</summary>
    [HideInInspector]
    public Vector3 Velocity
    {
        get
        {
            unsafe
            {
                Vec3 v;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_character_controller3d_get_velocity(Entity.Inner, (nint)(&v)),
                    "Failed to read CharacterController3D.Velocity");
                var velocity = new Vector3(v.X, v.Y, v.Z);
                return PhysicsGuards.RequireFinite(velocity, nameof(Velocity));
            }
        }
    }

    /// <summary>How close the character can get to colliders before being pushed back.</summary>
    [Range(0.001f, 0.1f)]
    public float SkinWidth
    {
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_character_controller3d_set_skin_width(Entity.Inner, value),
                "Failed to set CharacterController3D.SkinWidth");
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
                NativeMethods.acacia_character_controller3d_set_slope_limit(Entity.Inner, value),
                "Failed to set CharacterController3D.SlopeLimit");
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
                NativeMethods.acacia_character_controller3d_set_step_height(Entity.Inner, value),
                "Failed to set CharacterController3D.StepHeight");
        }
    }
}
