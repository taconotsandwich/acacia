#nullable enable
using Acacia.Engine.Mathematics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

public sealed partial class Rigidbody3D : Component3D
{
    internal Rigidbody3D(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    [Range(0f, 10f)]
    public float GravityScale
    {
        get
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                return data.GravityScale;
            }
        }
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                data.GravityScale = value;
                NativeMethods.acacia_rigidbody3d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    [Range(0f, 100f)]
    public float LinearDamping
    {
        get
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                return data.LinearDamping;
            }
        }
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                data.LinearDamping = value;
                NativeMethods.acacia_rigidbody3d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    [Range(0f, 100f)]
    public float AngularDamping
    {
        get
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                return data.AngularDamping;
            }
        }
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                data.AngularDamping = value;
                NativeMethods.acacia_rigidbody3d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    public float? MassOverride
    {
        get
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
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
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                if (checkedMassOverride is { } mass)
                {
                    data.HasMassOverride = 1;
                    data.MassOverride = mass;
                }
                else
                {
                    data.HasMassOverride = 0;
                }
                NativeMethods.acacia_rigidbody3d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    public BVec3 FreezeRotation
    {
        get
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                return data.FreezeRotation;
            }
        }
        set
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                data.FreezeRotation = value;
                NativeMethods.acacia_rigidbody3d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    public BVec3 FreezePosition
    {
        get
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                return data.FreezePosition;
            }
        }
        set
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                data.FreezePosition = value;
                NativeMethods.acacia_rigidbody3d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    public BodyType BodyType
    {
        get
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                return data.BodyType;
            }
        }
        set
        {
            value = PhysicsGuards.RequireBodyType(value, nameof(value));
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                data.BodyType = value;
                NativeMethods.acacia_rigidbody3d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    [Tooltip("Continuous collision detection")]
    public bool CcdEnabled
    {
        get
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                return data.CcdEnabled != 0;
            }
        }
        set
        {
            unsafe
            {
                FfiRigidbody3D data;
                NativeMethods.acacia_rigidbody3d_get(Entity.Inner, (nint)(&data));
                data.CcdEnabled = value ? (byte)1 : (byte)0;
                NativeMethods.acacia_rigidbody3d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Apply a continuous force to the rigidbody.</summary>
    public void AddForce(System.Numerics.Vector3 force)
    {
        force = PhysicsGuards.RequireFinite(force, nameof(force));
        unsafe
        {
            var ffiForce = new Vec3
            {
                X = force.X,
                Y = force.Y,
                Z = force.Z,
            };
            NativeMethods.acacia_rigidbody3d_add_force(Entity.Inner, (nint)(&ffiForce));
        }
    }

    /// <summary>Apply an instant impulse to the rigidbody.</summary>
    public void AddImpulse(System.Numerics.Vector3 impulse)
    {
        impulse = PhysicsGuards.RequireFinite(impulse, nameof(impulse));
        unsafe
        {
            var ffiImpulse = new Vec3
            {
                X = impulse.X,
                Y = impulse.Y,
                Z = impulse.Z,
            };
            NativeMethods.acacia_rigidbody3d_add_impulse(Entity.Inner, (nint)(&ffiImpulse));
        }
    }

    /// <summary>Apply a continuous torque to the rigidbody.</summary>
    public void AddTorque(System.Numerics.Vector3 torque)
    {
        torque = PhysicsGuards.RequireFinite(torque, nameof(torque));
        unsafe
        {
            var ffiTorque = new Vec3
            {
                X = torque.X,
                Y = torque.Y,
                Z = torque.Z,
            };
            NativeMethods.acacia_rigidbody3d_add_torque(Entity.Inner, (nint)(&ffiTorque));
        }
    }

    /// <summary>Apply an instant torque impulse to the rigidbody.</summary>
    public void AddTorqueImpulse(System.Numerics.Vector3 impulse)
    {
        impulse = PhysicsGuards.RequireFinite(impulse, nameof(impulse));
        unsafe
        {
            var ffiImpulse = new Vec3
            {
                X = impulse.X,
                Y = impulse.Y,
                Z = impulse.Z,
            };
            NativeMethods.acacia_rigidbody3d_add_torque_impulse(Entity.Inner, (nint)(&ffiImpulse));
        }
    }

    /// <summary>Apply a continuous force at a world-space position on the rigidbody.</summary>
    public void AddForceAtPosition(System.Numerics.Vector3 force, System.Numerics.Vector3 position)
    {
        force = PhysicsGuards.RequireFinite(force, nameof(force));
        position = PhysicsGuards.RequireFinite(position, nameof(position));
        unsafe
        {
            var ffiForce = new Vec3
            {
                X = force.X,
                Y = force.Y,
                Z = force.Z,
            };
            var ffiPosition = new Vec3
            {
                X = position.X,
                Y = position.Y,
                Z = position.Z,
            };
            NativeMethods.acacia_rigidbody3d_add_force_at_point(Entity.Inner, (nint)(&ffiForce), (nint)(&ffiPosition));
        }
    }

    /// <summary>Apply an instant impulse at a world-space position on the rigidbody.</summary>
    public void AddImpulseAtPosition(System.Numerics.Vector3 impulse, System.Numerics.Vector3 position)
    {
        impulse = PhysicsGuards.RequireFinite(impulse, nameof(impulse));
        position = PhysicsGuards.RequireFinite(position, nameof(position));
        unsafe
        {
            var ffiImpulse = new Vec3
            {
                X = impulse.X,
                Y = impulse.Y,
                Z = impulse.Z,
            };
            var ffiPosition = new Vec3
            {
                X = position.X,
                Y = position.Y,
                Z = position.Z,
            };
            NativeMethods.acacia_rigidbody3d_add_impulse_at_point(
                Entity.Inner,
                (nint)(&ffiImpulse),
                (nint)(&ffiPosition)
            );
        }
    }

    /// <summary>Linear velocity of the rigidbody.</summary>
    [HideInInspector]
    public System.Numerics.Vector3 LinearVelocity
    {
        get
        {
            unsafe
            {
                Vec3 v;
                NativeMethods.acacia_rigidbody3d_get_linear_velocity(Entity.Inner, (nint)(&v));
                return new System.Numerics.Vector3(v.X, v.Y, v.Z);
            }
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            unsafe
            {
                var v = new Vec3
                {
                    X = value.X,
                    Y = value.Y,
                    Z = value.Z,
                };
                NativeMethods.acacia_rigidbody3d_set_linear_velocity(Entity.Inner, (nint)(&v));
            }
        }
    }

    /// <summary>Angular velocity of the rigidbody.</summary>
    [HideInInspector]
    public System.Numerics.Vector3 AngularVelocity
    {
        get
        {
            unsafe
            {
                Vec3 v;
                NativeMethods.acacia_rigidbody3d_get_angular_velocity(Entity.Inner, (nint)(&v));
                return new System.Numerics.Vector3(v.X, v.Y, v.Z);
            }
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            unsafe
            {
                var v = new Vec3
                {
                    X = value.X,
                    Y = value.Y,
                    Z = value.Z,
                };
                NativeMethods.acacia_rigidbody3d_set_angular_velocity(Entity.Inner, (nint)(&v));
            }
        }
    }

    /// <summary>Move a kinematic rigidbody to a target position on the next physics step.</summary>
    public void MovePosition(System.Numerics.Vector3 target)
    {
        target = PhysicsGuards.RequireFinite(target, nameof(target));
        unsafe
        {
            var ffiTarget = new Vec3
            {
                X = target.X,
                Y = target.Y,
                Z = target.Z,
            };
            var status = NativeMethods.acacia_rigidbody3d_move_position(Entity.Inner, (nint)(&ffiTarget));
            if (status != StatusCode.Ok)
                throw new System.InvalidOperationException($"Rigidbody3D.MovePosition failed: {status}");
        }
    }

    /// <summary>Rotate a kinematic rigidbody to a target rotation on the next physics step.</summary>
    public void MoveRotation(System.Numerics.Quaternion target)
    {
        target = PhysicsGuards.RequireFinite(target, nameof(target));
        unsafe
        {
            var ffiTarget = new Quat
            {
                X = target.X,
                Y = target.Y,
                Z = target.Z,
                W = target.W,
            };
            var status = NativeMethods.acacia_rigidbody3d_move_rotation(Entity.Inner, (nint)(&ffiTarget));
            if (status != StatusCode.Ok)
                throw new System.InvalidOperationException($"Rigidbody3D.MoveRotation failed: {status}");
        }
    }

    /// <summary>The computed mass of the rigidbody (auto-computed from colliders or overridden).</summary>
    [HideInInspector]
    public float Mass => NativeMethods.acacia_rigidbody3d_get_mass(Entity.Inner);

    /// <summary>The world-space center of mass.</summary>
    [HideInInspector]
    public System.Numerics.Vector3 CenterOfMass
    {
        get
        {
            unsafe
            {
                Vec3 v;
                NativeMethods.acacia_rigidbody3d_get_center_of_mass(Entity.Inner, (nint)(&v));
                return new System.Numerics.Vector3(v.X, v.Y, v.Z);
            }
        }
    }

    /// <summary>Whether the rigidbody is currently sleeping (inactive due to no forces).</summary>
    [HideInInspector]
    public bool IsSleeping => NativeMethods.acacia_rigidbody3d_is_sleeping(Entity.Inner) != 0;

    /// <summary>Wake up a sleeping rigidbody, forcing it to participate in physics again.</summary>
    public void WakeUp() => NativeMethods.acacia_rigidbody3d_wake_up(Entity.Inner);

    /// <summary>Put the rigidbody to sleep.</summary>
    public void Sleep() => NativeMethods.acacia_rigidbody3d_sleep(Entity.Inner);
}
