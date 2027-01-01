#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics2D;

/// <summary>
/// 2D rigid body component. Wraps the native <c>Rigidbody2D</c> backed by rapier2d.
/// Mirrors <c>Rigidbody3D</c> for the 2D physics world.
/// </summary>
/// <remarks>
/// Every member throws <see cref="RigidbodyException"/> when the entity is gone or has no rigidbody. The
/// physics body is created by the next physics step after the component is added; the settings and the velocities
/// work before that.
/// </remarks>
public sealed partial class Rigidbody2D : Component2D
{
    internal Rigidbody2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>Return the entity's native Rigidbody2D wrapper, throwing if absent.</summary>
    public static Rigidbody2D Of(Entity entity) =>
        ComponentRegistry.TryGet<Rigidbody2D>(entity, out var rigidbody)
            ? rigidbody!
            : throw new RigidbodyException(
                RigidbodyError.MissingRigidbody,
                "Entity does not have a Rigidbody2D component."
            );

    /// <summary>Gravity scale applied to this body. <c>0</c> disables gravity for this body.</summary>
    [Range(0f, 10f)]
    public float GravityScale
    {
        get => ReadData().GravityScale;
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiRigidbody2D data = ReadData();
            data.GravityScale = value;
            WriteData(in data);
        }
    }

    /// <summary>Linear damping coefficient.</summary>
    [Range(0f, 100f)]
    public float LinearDamping
    {
        get => ReadData().LinearDamping;
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiRigidbody2D data = ReadData();
            data.LinearDamping = value;
            WriteData(in data);
        }
    }

    /// <summary>Angular damping coefficient (scalar in 2D).</summary>
    [Range(0f, 100f)]
    public float AngularDamping
    {
        get => ReadData().AngularDamping;
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiRigidbody2D data = ReadData();
            data.AngularDamping = value;
            WriteData(in data);
        }
    }

    /// <summary>Optional explicit mass override. <c>null</c> means mass is computed from colliders.</summary>
    public float? MassOverride
    {
        get
        {
            FfiRigidbody2D data = ReadData();
            return data.HasMassOverride != 0 ? data.MassOverride : null;
        }
        set
        {
            float? checkedMassOverride = value is { } massOverride
                ? PhysicsGuards.RequirePositive(massOverride, nameof(value))
                : null;
            FfiRigidbody2D data = ReadData();
            data.HasMassOverride = checkedMassOverride.HasValue ? (byte)1 : (byte)0;
            data.MassOverride = checkedMassOverride.GetValueOrDefault();
            WriteData(in data);
        }
    }

    /// <summary>Lock rotation around Z. (2D bodies only rotate around Z.)</summary>
    public bool FreezeRotation
    {
        get => ReadData().FreezeRotation != 0;
        set
        {
            FfiRigidbody2D data = ReadData();
            data.FreezeRotation = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    /// <summary>Per-axis position lock for the X and Y components.</summary>
    public BVec2 FreezePosition
    {
        get => ReadData().FreezePosition;
        set
        {
            FfiRigidbody2D data = ReadData();
            data.FreezePosition = value;
            WriteData(in data);
        }
    }

    /// <summary>Body type controls how the body responds to forces and constraints.</summary>
    public BodyType BodyType
    {
        get => ReadData().BodyType;
        set
        {
            value = PhysicsGuards.RequireBodyType(value, nameof(value));
            FfiRigidbody2D data = ReadData();
            data.BodyType = value;
            WriteData(in data);
        }
    }

    /// <summary>
    /// Continuous collision detection flag for fast-moving dynamic bodies.
    /// </summary>
    [Tooltip("Continuous collision detection")]
    public bool CcdEnabled
    {
        get => ReadData().CcdEnabled != 0;
        set
        {
            FfiRigidbody2D data = ReadData();
            data.CcdEnabled = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    /// <summary>
    /// Which 2D physics world this body lives in. Default world is <c>0</c>.
    /// Changing this between two writes triggers a rapier-side body rebuild.
    /// </summary>
    public uint WorldId
    {
        get => ReadData().WorldId;
        set
        {
            FfiRigidbody2D data = ReadData();
            data.WorldId = value;
            WriteData(in data);
        }
    }

    /// <summary>Render-rate interpolation mode for this body.</summary>
    public Interpolation Interpolation
    {
        get => (Interpolation)ReadData().Interpolation;
        set
        {
            value = PhysicsGuards.RequireInterpolation(value, nameof(value));
            FfiRigidbody2D data = ReadData();
            data.Interpolation = (byte)value;
            WriteData(in data);
        }
    }

    /// <summary>
    /// Linear velocity of the rigid body. A velocity set before the physics body exists is kept and applied when the
    /// body is created; until then this reads the kept velocity, or zero when none was set.
    /// </summary>
    [HideInInspector]
    public unsafe Vector2 LinearVelocity
    {
        get =>
            PhysicsGuards.ReadNativeVector2(
                Entity,
                NativeMethods.acacia_rigidbody2d_get_linear_velocity,
                "Failed to read Rigidbody2D.LinearVelocity",
                nameof(LinearVelocity),
                RigidbodyException.From
            );
        set
        {
            Vec2 velocity = ToVec2(PhysicsGuards.RequireFinite(value, nameof(value)));
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_rigidbody2d_set_linear_velocity(Entity, (nint)(&velocity)),
                "Failed to set Rigidbody2D.LinearVelocity",
                RigidbodyException.From
            );
        }
    }

    /// <summary>
    /// Angular velocity (scalar, radians/sec). A velocity set before the physics body exists is kept and applied when
    /// the body is created; until then this reads the kept velocity, or zero when none was set.
    /// </summary>
    [HideInInspector]
    public unsafe float AngularVelocity
    {
        get
        {
            float velocity;
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_rigidbody2d_get_angular_velocity(Entity, (nint)(&velocity)),
                "Failed to read Rigidbody2D.AngularVelocity",
                RigidbodyException.From
            );
            return velocity;
        }
        set =>
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_rigidbody2d_set_angular_velocity(
                    Entity,
                    PhysicsGuards.RequireFinite(value, nameof(value))
                ),
                "Failed to set Rigidbody2D.AngularVelocity",
                RigidbodyException.From
            );
    }

    /// <summary>Queue a continuous force for the next physics step.</summary>
    public unsafe void AddForce(Vector2 force)
    {
        Vec2 nativeForce = ToVec2(PhysicsGuards.RequireFinite(force, nameof(force)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody2d_add_force(Entity, (nint)(&nativeForce)),
            "Failed to add a force to Rigidbody2D",
            RigidbodyException.From
        );
    }

    /// <summary>Queue an instant impulse for the next physics step.</summary>
    public unsafe void AddImpulse(Vector2 impulse)
    {
        Vec2 nativeImpulse = ToVec2(PhysicsGuards.RequireFinite(impulse, nameof(impulse)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody2d_add_impulse(Entity, (nint)(&nativeImpulse)),
            "Failed to add an impulse to Rigidbody2D",
            RigidbodyException.From
        );
    }

    /// <summary>Queue a continuous torque (scalar) for the next physics step.</summary>
    public void AddTorque(float torque) =>
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody2d_add_torque(Entity, PhysicsGuards.RequireFinite(torque, nameof(torque))),
            "Failed to add a torque to Rigidbody2D",
            RigidbodyException.From
        );

    /// <summary>Queue an instant torque impulse (scalar) for the next physics step.</summary>
    public void AddTorqueImpulse(float impulse) =>
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody2d_add_torque_impulse(
                Entity,
                PhysicsGuards.RequireFinite(impulse, nameof(impulse))
            ),
            "Failed to add a torque impulse to Rigidbody2D",
            RigidbodyException.From
        );

    /// <summary>Queue a continuous force at a world-space position for the next physics step.</summary>
    public unsafe void AddForceAtPosition(Vector2 force, Vector2 position)
    {
        Vec2 nativeForce = ToVec2(PhysicsGuards.RequireFinite(force, nameof(force)));
        Vec2 nativePosition = ToVec2(PhysicsGuards.RequireFinite(position, nameof(position)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody2d_add_force_at_point(Entity, (nint)(&nativeForce), (nint)(&nativePosition)),
            "Failed to add a force at a position to Rigidbody2D",
            RigidbodyException.From
        );
    }

    /// <summary>Queue an instant impulse at a world-space position for the next physics step.</summary>
    public unsafe void AddImpulseAtPosition(Vector2 impulse, Vector2 position)
    {
        Vec2 nativeImpulse = ToVec2(PhysicsGuards.RequireFinite(impulse, nameof(impulse)));
        Vec2 nativePosition = ToVec2(PhysicsGuards.RequireFinite(position, nameof(position)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody2d_add_impulse_at_point(
                Entity,
                (nint)(&nativeImpulse),
                (nint)(&nativePosition)
            ),
            "Failed to add an impulse at a position to Rigidbody2D",
            RigidbodyException.From
        );
    }

    /// <summary>Wake up a sleeping body so it participates in physics again.</summary>
    public void WakeUp() =>
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody2d_wake_up(Entity),
            "Failed to wake up Rigidbody2D",
            RigidbodyException.From
        );

    private FfiRigidbody2D ReadData() =>
        PhysicsGuards.ReadNativeStruct<FfiRigidbody2D>(
            Entity,
            NativeMethods.acacia_rigidbody2d_get,
            "Failed to read Rigidbody2D",
            RigidbodyException.From
        );

    private void WriteData(in FfiRigidbody2D data) =>
        PhysicsGuards.WriteNativeStruct(
            Entity,
            in data,
            NativeMethods.acacia_rigidbody2d_set,
            "Failed to write Rigidbody2D",
            RigidbodyException.From
        );

    private static Vec2 ToVec2(Vector2 value) => new() { X = value.X, Y = value.Y };
}
