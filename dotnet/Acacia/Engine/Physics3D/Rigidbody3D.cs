#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

/// <summary>
/// 3D rigid body component. Wraps the native <c>Rigidbody3D</c>.
/// </summary>
/// <remarks>
/// Every member throws <see cref="RigidbodyException"/> when the entity is gone or has no rigidbody. The
/// physics body is created by the next physics step after the component is added; the settings and the velocities
/// work before that.
/// </remarks>
public sealed partial class Rigidbody3D : Component3D
{
    internal Rigidbody3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    [Range(0f, 10f)]
    public float GravityScale
    {
        get => ReadData().GravityScale;
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiRigidbody3D data = ReadData();
            data.GravityScale = value;
            WriteData(in data);
        }
    }

    [Range(0f, 100f)]
    public float LinearDamping
    {
        get => ReadData().LinearDamping;
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiRigidbody3D data = ReadData();
            data.LinearDamping = value;
            WriteData(in data);
        }
    }

    [Range(0f, 100f)]
    public float AngularDamping
    {
        get => ReadData().AngularDamping;
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiRigidbody3D data = ReadData();
            data.AngularDamping = value;
            WriteData(in data);
        }
    }

    public float? MassOverride
    {
        get
        {
            FfiRigidbody3D data = ReadData();
            return data.HasMassOverride != 0 ? data.MassOverride : null;
        }
        set
        {
            float? checkedMassOverride = value is { } massOverride
                ? PhysicsGuards.RequirePositive(massOverride, nameof(value))
                : null;
            FfiRigidbody3D data = ReadData();
            data.HasMassOverride = checkedMassOverride.HasValue ? (byte)1 : (byte)0;
            data.MassOverride = checkedMassOverride.GetValueOrDefault();
            WriteData(in data);
        }
    }

    public BVec3 FreezeRotation
    {
        get => ReadData().FreezeRotation;
        set
        {
            FfiRigidbody3D data = ReadData();
            data.FreezeRotation = value;
            WriteData(in data);
        }
    }

    public BVec3 FreezePosition
    {
        get => ReadData().FreezePosition;
        set
        {
            FfiRigidbody3D data = ReadData();
            data.FreezePosition = value;
            WriteData(in data);
        }
    }

    public BodyType BodyType
    {
        get => ReadData().BodyType;
        set
        {
            value = PhysicsGuards.RequireBodyType(value, nameof(value));
            FfiRigidbody3D data = ReadData();
            data.BodyType = value;
            WriteData(in data);
        }
    }

    [Tooltip("Continuous collision detection")]
    public bool CcdEnabled
    {
        get => ReadData().CcdEnabled != 0;
        set
        {
            FfiRigidbody3D data = ReadData();
            data.CcdEnabled = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    /// <summary>Queue a continuous force for the next physics step.</summary>
    public unsafe void AddForce(Vector3 force)
    {
        Vec3 nativeForce = ToVec3(PhysicsGuards.RequireFinite(force, nameof(force)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody3d_add_force(Entity, (nint)(&nativeForce)),
            "Failed to add a force to Rigidbody3D",
            RigidbodyException.From
        );
    }

    /// <summary>Queue an instant impulse for the next physics step.</summary>
    public unsafe void AddImpulse(Vector3 impulse)
    {
        Vec3 nativeImpulse = ToVec3(PhysicsGuards.RequireFinite(impulse, nameof(impulse)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody3d_add_impulse(Entity, (nint)(&nativeImpulse)),
            "Failed to add an impulse to Rigidbody3D",
            RigidbodyException.From
        );
    }

    /// <summary>Queue a continuous torque for the next physics step.</summary>
    public unsafe void AddTorque(Vector3 torque)
    {
        Vec3 nativeTorque = ToVec3(PhysicsGuards.RequireFinite(torque, nameof(torque)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody3d_add_torque(Entity, (nint)(&nativeTorque)),
            "Failed to add a torque to Rigidbody3D",
            RigidbodyException.From
        );
    }

    /// <summary>Queue an instant torque impulse for the next physics step.</summary>
    public unsafe void AddTorqueImpulse(Vector3 impulse)
    {
        Vec3 nativeImpulse = ToVec3(PhysicsGuards.RequireFinite(impulse, nameof(impulse)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody3d_add_torque_impulse(Entity, (nint)(&nativeImpulse)),
            "Failed to add a torque impulse to Rigidbody3D",
            RigidbodyException.From
        );
    }

    /// <summary>Queue a continuous force at a world-space position for the next physics step.</summary>
    public unsafe void AddForceAtPosition(Vector3 force, Vector3 position)
    {
        Vec3 nativeForce = ToVec3(PhysicsGuards.RequireFinite(force, nameof(force)));
        Vec3 nativePosition = ToVec3(PhysicsGuards.RequireFinite(position, nameof(position)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody3d_add_force_at_point(Entity, (nint)(&nativeForce), (nint)(&nativePosition)),
            "Failed to add a force at a position to Rigidbody3D",
            RigidbodyException.From
        );
    }

    /// <summary>Queue an instant impulse at a world-space position for the next physics step.</summary>
    public unsafe void AddImpulseAtPosition(Vector3 impulse, Vector3 position)
    {
        Vec3 nativeImpulse = ToVec3(PhysicsGuards.RequireFinite(impulse, nameof(impulse)));
        Vec3 nativePosition = ToVec3(PhysicsGuards.RequireFinite(position, nameof(position)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody3d_add_impulse_at_point(
                Entity,
                (nint)(&nativeImpulse),
                (nint)(&nativePosition)
            ),
            "Failed to add an impulse at a position to Rigidbody3D",
            RigidbodyException.From
        );
    }

    /// <summary>
    /// Linear velocity of the rigidbody. A velocity set before the physics body exists is kept and applied when the
    /// body is created; until then this reads the kept velocity, or zero when none was set.
    /// </summary>
    [HideInInspector]
    public unsafe Vector3 LinearVelocity
    {
        get =>
            PhysicsGuards.ReadNativeVector3(
                Entity,
                NativeMethods.acacia_rigidbody3d_get_linear_velocity,
                "Failed to read Rigidbody3D.LinearVelocity",
                nameof(LinearVelocity),
                RigidbodyException.From
            );
        set
        {
            Vec3 velocity = ToVec3(PhysicsGuards.RequireFinite(value, nameof(value)));
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_rigidbody3d_set_linear_velocity(Entity, (nint)(&velocity)),
                "Failed to set Rigidbody3D.LinearVelocity",
                RigidbodyException.From
            );
        }
    }

    /// <summary>
    /// Angular velocity of the rigidbody, in radians per second. A velocity set before the physics body exists is
    /// kept and applied when the body is created; until then this reads the kept velocity, or zero when none was set.
    /// </summary>
    [HideInInspector]
    public unsafe Vector3 AngularVelocity
    {
        get =>
            PhysicsGuards.ReadNativeVector3(
                Entity,
                NativeMethods.acacia_rigidbody3d_get_angular_velocity,
                "Failed to read Rigidbody3D.AngularVelocity",
                nameof(AngularVelocity),
                RigidbodyException.From
            );
        set
        {
            Vec3 velocity = ToVec3(PhysicsGuards.RequireFinite(value, nameof(value)));
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_rigidbody3d_set_angular_velocity(Entity, (nint)(&velocity)),
                "Failed to set Rigidbody3D.AngularVelocity",
                RigidbodyException.From
            );
        }
    }

    /// <summary>Move a kinematic rigidbody to a target position on the next physics step.</summary>
    public unsafe void MovePosition(Vector3 target)
    {
        Vec3 nativeTarget = ToVec3(PhysicsGuards.RequireFinite(target, nameof(target)));
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody3d_move_position(Entity, (nint)(&nativeTarget)),
            "Failed to move Rigidbody3D to a position",
            RigidbodyException.From
        );
    }

    /// <summary>Rotate a kinematic rigidbody to a target rotation on the next physics step.</summary>
    public unsafe void MoveRotation(Quaternion target)
    {
        target = PhysicsGuards.RequireFinite(target, nameof(target));
        var nativeTarget = new Quat
        {
            X = target.X,
            Y = target.Y,
            Z = target.Z,
            W = target.W,
        };
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody3d_move_rotation(Entity, (nint)(&nativeTarget)),
            "Failed to move Rigidbody3D to a rotation",
            RigidbodyException.From
        );
    }

    /// <summary>
    /// The computed mass of the rigidbody (auto-computed from colliders or overridden).
    /// </summary>
    [HideInInspector]
    public unsafe float Mass
    {
        get
        {
            float mass;
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_rigidbody3d_get_mass(Entity, (nint)(&mass)),
                "Failed to read Rigidbody3D.Mass",
                RigidbodyException.From
            );
            return mass;
        }
    }

    /// <summary>The world-space center of mass.</summary>
    [HideInInspector]
    public Vector3 CenterOfMass =>
        PhysicsGuards.ReadNativeVector3(
            Entity,
            NativeMethods.acacia_rigidbody3d_get_center_of_mass,
            "Failed to read Rigidbody3D.CenterOfMass",
            nameof(CenterOfMass),
            RigidbodyException.From
        );

    /// <summary>Whether the rigidbody is currently sleeping (inactive due to no forces).</summary>
    [HideInInspector]
    public bool IsSleeping =>
        PhysicsGuards.ReadNativeBool(
            Entity,
            NativeMethods.acacia_rigidbody3d_is_sleeping,
            "Failed to read Rigidbody3D.IsSleeping",
            nameof(IsSleeping),
            RigidbodyException.From
        );

    /// <summary>Wake up a sleeping rigidbody, forcing it to participate in physics again.</summary>
    public void WakeUp() =>
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody3d_wake_up(Entity),
            "Failed to wake up Rigidbody3D",
            RigidbodyException.From
        );

    /// <summary>Put the rigidbody to sleep.</summary>
    public void Sleep() =>
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_rigidbody3d_sleep(Entity),
            "Failed to put Rigidbody3D to sleep",
            RigidbodyException.From
        );

    private FfiRigidbody3D ReadData() =>
        PhysicsGuards.ReadNativeStruct<FfiRigidbody3D>(
            Entity,
            NativeMethods.acacia_rigidbody3d_get,
            "Failed to read Rigidbody3D",
            RigidbodyException.From
        );

    private void WriteData(in FfiRigidbody3D data) =>
        PhysicsGuards.WriteNativeStruct(
            Entity,
            in data,
            NativeMethods.acacia_rigidbody3d_set,
            "Failed to write Rigidbody3D",
            RigidbodyException.From
        );

    private static Vec3 ToVec3(Vector3 value) =>
        new()
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };
}
