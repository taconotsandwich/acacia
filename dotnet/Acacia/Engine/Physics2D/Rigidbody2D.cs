#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics2D;

/// <summary>
/// 2D rigid body component. Wraps the native <c>Rigidbody2D</c> backed by rapier2d.
/// Mirrors <c>Rigidbody3D</c> for the 2D physics world.
/// </summary>
public sealed partial class Rigidbody2D : Component2D
{
    internal Rigidbody2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }

    /// <summary>Return the entity's native Rigidbody2D wrapper, throwing if absent.</summary>
    public static Rigidbody2D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<Rigidbody2D>(entity.Inner, out var rigidbody)
            ? rigidbody!
            : throw new InvalidOperationException("Entity does not have a Rigidbody2D component.");

    /// <summary>Gravity scale applied to this body. <c>0</c> disables gravity for this body.</summary>
    [Range(0f, 10f)]
    public float GravityScale
    {
        get
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                return data.GravityScale;
            }
        }
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                data.GravityScale = value;
                NativeMethods.acacia_rigidbody2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Linear damping coefficient.</summary>
    [Range(0f, 100f)]
    public float LinearDamping
    {
        get
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                return data.LinearDamping;
            }
        }
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                data.LinearDamping = value;
                NativeMethods.acacia_rigidbody2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Angular damping coefficient (scalar in 2D).</summary>
    [Range(0f, 100f)]
    public float AngularDamping
    {
        get
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                return data.AngularDamping;
            }
        }
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                data.AngularDamping = value;
                NativeMethods.acacia_rigidbody2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Optional explicit mass override. <c>null</c> means mass is computed from colliders.</summary>
    public float? MassOverride
    {
        get
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                return data.HasMassOverride != 0 ? data.MassOverride : null;
            }
        }
        set
        {
            float? checkedMassOverride = value is { } massOverride
                ? PhysicsGuards.RequirePositive(massOverride, nameof(value))
                : null;
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                if (checkedMassOverride is { } mass)
                {
                    data.HasMassOverride = 1;
                    data.MassOverride = mass;
                }
                else
                {
                    data.HasMassOverride = 0;
                    data.MassOverride = 0f;
                }
                NativeMethods.acacia_rigidbody2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Lock rotation around Z. (2D bodies only rotate around Z.)</summary>
    public bool FreezeRotation
    {
        get
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                return data.FreezeRotation != 0;
            }
        }
        set
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                data.FreezeRotation = value ? (byte)1 : (byte)0;
                NativeMethods.acacia_rigidbody2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Per-axis position lock for the X and Y components.</summary>
    public BVec2 FreezePosition
    {
        get
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                return data.FreezePosition;
            }
        }
        set
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                data.FreezePosition = value;
                NativeMethods.acacia_rigidbody2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Body type controls how the body responds to forces and constraints.</summary>
    public BodyType BodyType
    {
        get
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                return data.BodyType;
            }
        }
        set
        {
            value = PhysicsGuards.RequireBodyType(value, nameof(value));
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                data.BodyType = value;
                NativeMethods.acacia_rigidbody2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>
    /// Continuous collision detection flag for fast-moving dynamic bodies.
    /// </summary>
    [Tooltip("Continuous collision detection")]
    public bool CcdEnabled
    {
        get
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                return data.CcdEnabled != 0;
            }
        }
        set
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                data.CcdEnabled = value ? (byte)1 : (byte)0;
                NativeMethods.acacia_rigidbody2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>
    /// Which 2D physics world this body lives in. Default world is <c>0</c>.
    /// Changing this between two writes triggers a rapier-side body rebuild.
    /// </summary>
    public uint WorldId
    {
        get
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                return data.WorldId;
            }
        }
        set
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                data.WorldId = value;
                NativeMethods.acacia_rigidbody2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Render-rate interpolation mode for this body.</summary>
    public Interpolation Interpolation
    {
        get
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                return (Interpolation)data.Interpolation;
            }
        }
        set
        {
            value = PhysicsGuards.RequireInterpolation(value, nameof(value));
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody2d_get(Entity.Inner, (nint)(&data));
                data.Interpolation = (byte)value;
                NativeMethods.acacia_rigidbody2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Linear velocity of the rigid body, read live from the rapier body.</summary>
    [HideInInspector]
    public Vector2 LinearVelocity
    {
        get
        {
            unsafe
            {
                Vec2 v;
                NativeMethods.acacia_rigidbody2d_get_linear_velocity(Entity.Inner, (nint)(&v));
                return new Vector2(v.X, v.Y);
            }
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            unsafe
            {
                var v = new Vec2 { X = value.X, Y = value.Y };
                NativeMethods.acacia_rigidbody2d_set_linear_velocity(Entity.Inner, (nint)(&v));
            }
        }
    }

    /// <summary>Angular velocity (scalar, radians/sec). Read live from the rapier body.</summary>
    [HideInInspector]
    public float AngularVelocity
    {
        get
        {
            unsafe
            {
                float v;
                NativeMethods.acacia_rigidbody2d_get_angular_velocity(Entity.Inner, (nint)(&v));
                return v;
            }
        }
        set =>
            NativeMethods.acacia_rigidbody2d_set_angular_velocity(
                Entity.Inner,
                PhysicsGuards.RequireFinite(value, nameof(value))
            );
    }

    /// <summary>Queue a continuous force for the next physics step.</summary>
    public void AddForce(Vector2 force)
    {
        force = PhysicsGuards.RequireFinite(force, nameof(force));
        unsafe
        {
            var f = new Vec2 { X = force.X, Y = force.Y };
            NativeMethods.acacia_rigidbody2d_add_force(Entity.Inner, (nint)(&f));
        }
    }

    /// <summary>Queue an instant impulse for the next physics step.</summary>
    public void AddImpulse(Vector2 impulse)
    {
        impulse = PhysicsGuards.RequireFinite(impulse, nameof(impulse));
        unsafe
        {
            var i = new Vec2 { X = impulse.X, Y = impulse.Y };
            NativeMethods.acacia_rigidbody2d_add_impulse(Entity.Inner, (nint)(&i));
        }
    }

    /// <summary>Queue a continuous torque (scalar) for the next physics step.</summary>
    public void AddTorque(float torque) =>
        NativeMethods.acacia_rigidbody2d_add_torque(Entity.Inner, PhysicsGuards.RequireFinite(torque, nameof(torque)));

    /// <summary>Queue an instant torque impulse (scalar) for the next physics step.</summary>
    public void AddTorqueImpulse(float impulse) =>
        NativeMethods.acacia_rigidbody2d_add_torque_impulse(
            Entity.Inner,
            PhysicsGuards.RequireFinite(impulse, nameof(impulse))
        );

    /// <summary>Queue a continuous force at a world-space position for the next physics step.</summary>
    public void AddForceAtPosition(Vector2 force, Vector2 position)
    {
        force = PhysicsGuards.RequireFinite(force, nameof(force));
        position = PhysicsGuards.RequireFinite(position, nameof(position));
        unsafe
        {
            var f = new Vec2 { X = force.X, Y = force.Y };
            var p = new Vec2 { X = position.X, Y = position.Y };
            NativeMethods.acacia_rigidbody2d_add_force_at_point(Entity.Inner, (nint)(&f), (nint)(&p));
        }
    }

    /// <summary>Queue an instant impulse at a world-space position for the next physics step.</summary>
    public void AddImpulseAtPosition(Vector2 impulse, Vector2 position)
    {
        impulse = PhysicsGuards.RequireFinite(impulse, nameof(impulse));
        position = PhysicsGuards.RequireFinite(position, nameof(position));
        unsafe
        {
            var i = new Vec2 { X = impulse.X, Y = impulse.Y };
            var p = new Vec2 { X = position.X, Y = position.Y };
            NativeMethods.acacia_rigidbody2d_add_impulse_at_point(Entity.Inner, (nint)(&i), (nint)(&p));
        }
    }

    /// <summary>Wake up a sleeping body so it participates in physics again.</summary>
    public void WakeUp() => NativeMethods.acacia_rigidbody2d_wake_up(Entity.Inner);
}
