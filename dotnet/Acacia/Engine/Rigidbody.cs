#nullable enable
using System.Runtime.InteropServices;

namespace Acacia.Engine;

public sealed partial class Rigidbody : Component
{
    internal Rigidbody(EntityRef entity) { Entity = entity; Transform = new Transform(entity.Inner); }

    private AcaciaScript? SyncedScript
    {
        get
        {
            var cs = BuiltinSync.CurrentScript;
            if (cs != null
                && cs._builtinSyncActive
                && (cs._builtinHasBits & BuiltinSync.HasRigidbody) != 0
                && cs.Entity.Inner.Bits == Entity.Inner.Bits)
            {
                return cs;
            }
            return null;
        }
    }

    [Range(0f, 10f)]
    public float GravityScale
    {
        get
        {
            var cs = SyncedScript;
            if (cs != null) return cs._syncRigidbody.GravityScale;
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); return data.GravityScale; }
        }
        set
        {
            var cs = SyncedScript;
            if (cs != null) { cs._syncRigidbody.GravityScale = value; cs._builtinDirtyBits |= BuiltinSync.DirtyRigidbody; return; }
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); data.GravityScale = value; NativeMethods.acacia_rigidbody_set(Entity.Inner, (nint)(&data)); }
        }
    }

    [Range(0f, 100f)]
    public float LinearDamping
    {
        get
        {
            var cs = SyncedScript;
            if (cs != null) return cs._syncRigidbody.LinearDamping;
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); return data.LinearDamping; }
        }
        set
        {
            var cs = SyncedScript;
            if (cs != null) { cs._syncRigidbody.LinearDamping = value; cs._builtinDirtyBits |= BuiltinSync.DirtyRigidbody; return; }
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); data.LinearDamping = value; NativeMethods.acacia_rigidbody_set(Entity.Inner, (nint)(&data)); }
        }
    }

    [Range(0f, 100f)]
    public float AngularDamping
    {
        get
        {
            var cs = SyncedScript;
            if (cs != null) return cs._syncRigidbody.AngularDamping;
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); return data.AngularDamping; }
        }
        set
        {
            var cs = SyncedScript;
            if (cs != null) { cs._syncRigidbody.AngularDamping = value; cs._builtinDirtyBits |= BuiltinSync.DirtyRigidbody; return; }
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); data.AngularDamping = value; NativeMethods.acacia_rigidbody_set(Entity.Inner, (nint)(&data)); }
        }
    }

    public float? MassOverride
    {
        get
        {
            var cs = SyncedScript;
            if (cs != null) return cs._syncRigidbody.HasMassOverride != 0 ? cs._syncRigidbody.MassOverride : null;
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); return data.HasMassOverride != 0 ? data.MassOverride : null; }
        }
        set
        {
            var cs = SyncedScript;
            if (cs != null)
            {
                if (value == null) { cs._syncRigidbody.HasMassOverride = 0; }
                else { cs._syncRigidbody.HasMassOverride = 1; cs._syncRigidbody.MassOverride = value.Value; }
                cs._builtinDirtyBits |= BuiltinSync.DirtyRigidbody;
                return;
            }
            unsafe
            {
                FfiRigidbody data;
                NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data));
                if (value == null) { data.HasMassOverride = 0; }
                else { data.HasMassOverride = 1; data.MassOverride = value.Value; }
                NativeMethods.acacia_rigidbody_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    public BVec3 FreezeRotation
    {
        get
        {
            var cs = SyncedScript;
            if (cs != null)
            {
                ref var rb = ref cs._syncRigidbody;
                return new BVec3 { X = rb.FreezeRotationX, Y = rb.FreezeRotationY, Z = rb.FreezeRotationZ };
            }
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); return data.FreezeRotation; }
        }
        set
        {
            var cs = SyncedScript;
            if (cs != null)
            {
                cs._syncRigidbody.FreezeRotationX = value.X;
                cs._syncRigidbody.FreezeRotationY = value.Y;
                cs._syncRigidbody.FreezeRotationZ = value.Z;
                cs._builtinDirtyBits |= BuiltinSync.DirtyRigidbody;
                return;
            }
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); data.FreezeRotation = value; NativeMethods.acacia_rigidbody_set(Entity.Inner, (nint)(&data)); }
        }
    }

    public BVec3 FreezePosition
    {
        get
        {
            var cs = SyncedScript;
            if (cs != null)
            {
                ref var rb = ref cs._syncRigidbody;
                return new BVec3 { X = rb.FreezePositionX, Y = rb.FreezePositionY, Z = rb.FreezePositionZ };
            }
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); return data.FreezePosition; }
        }
        set
        {
            var cs = SyncedScript;
            if (cs != null)
            {
                cs._syncRigidbody.FreezePositionX = value.X;
                cs._syncRigidbody.FreezePositionY = value.Y;
                cs._syncRigidbody.FreezePositionZ = value.Z;
                cs._builtinDirtyBits |= BuiltinSync.DirtyRigidbody;
                return;
            }
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); data.FreezePosition = value; NativeMethods.acacia_rigidbody_set(Entity.Inner, (nint)(&data)); }
        }
    }

    public BodyType BodyType
    {
        get
        {
            var cs = SyncedScript;
            if (cs != null) return (BodyType)cs._syncRigidbody.BodyType;
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); return data.BodyType; }
        }
        set
        {
            var cs = SyncedScript;
            if (cs != null) { cs._syncRigidbody.BodyType = (byte)value; cs._builtinDirtyBits |= BuiltinSync.DirtyRigidbody; return; }
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); data.BodyType = value; NativeMethods.acacia_rigidbody_set(Entity.Inner, (nint)(&data)); }
        }
    }

    [Tooltip("Continuous collision detection")]
    public bool CcdEnabled
    {
        get
        {
            var cs = SyncedScript;
            if (cs != null) return cs._syncRigidbody.CcdEnabled != 0;
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); return data.CcdEnabled != 0; }
        }
        set
        {
            var cs = SyncedScript;
            if (cs != null) { cs._syncRigidbody.CcdEnabled = value ? (byte)1 : (byte)0; cs._builtinDirtyBits |= BuiltinSync.DirtyRigidbody; return; }
            unsafe { FfiRigidbody data; NativeMethods.acacia_rigidbody_get(Entity.Inner, (nint)(&data)); data.CcdEnabled = value ? (byte)1 : (byte)0; NativeMethods.acacia_rigidbody_set(Entity.Inner, (nint)(&data)); }
        }
    }

    /// <summary>Apply a continuous force to the rigidbody.</summary>
    public void AddForce(System.Numerics.Vector3 force)
    {
        unsafe
        {
            var _force = new Vec3 { X = force.X, Y = force.Y, Z = force.Z };
            NativeMethods.acacia_rigidbody_add_force(Entity.Inner, (nint)(&_force));
        }
    }

    /// <summary>Apply an instant impulse to the rigidbody.</summary>
    public void AddImpulse(System.Numerics.Vector3 impulse)
    {
        unsafe
        {
            var _impulse = new Vec3 { X = impulse.X, Y = impulse.Y, Z = impulse.Z };
            NativeMethods.acacia_rigidbody_add_impulse(Entity.Inner, (nint)(&_impulse));
        }
    }

    /// <summary>Apply a continuous torque to the rigidbody.</summary>
    public void AddTorque(System.Numerics.Vector3 torque)
    {
        unsafe
        {
            var _torque = new Vec3 { X = torque.X, Y = torque.Y, Z = torque.Z };
            NativeMethods.acacia_rigidbody_add_torque(Entity.Inner, (nint)(&_torque));
        }
    }

    /// <summary>Apply an instant torque impulse to the rigidbody.</summary>
    public void AddTorqueImpulse(System.Numerics.Vector3 impulse)
    {
        unsafe
        {
            var _impulse = new Vec3 { X = impulse.X, Y = impulse.Y, Z = impulse.Z };
            NativeMethods.acacia_rigidbody_add_torque_impulse(Entity.Inner, (nint)(&_impulse));
        }
    }

    /// <summary>Linear velocity of the rigidbody.</summary>
    [HideInInspector]
    public System.Numerics.Vector3 Velocity
    {
        get
        {
            unsafe
            {
                Vec3 _v;
                NativeMethods.acacia_rigidbody_get_velocity(Entity.Inner, (nint)(&_v));
                return new System.Numerics.Vector3(_v.X, _v.Y, _v.Z);
            }
        }
        set
        {
            unsafe
            {
                var _v = new Vec3 { X = value.X, Y = value.Y, Z = value.Z };
                NativeMethods.acacia_rigidbody_set_velocity(Entity.Inner, (nint)(&_v));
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
                Vec3 _v;
                NativeMethods.acacia_rigidbody_get_angular_velocity(Entity.Inner, (nint)(&_v));
                return new System.Numerics.Vector3(_v.X, _v.Y, _v.Z);
            }
        }
        set
        {
            unsafe
            {
                var _v = new Vec3 { X = value.X, Y = value.Y, Z = value.Z };
                NativeMethods.acacia_rigidbody_set_angular_velocity(Entity.Inner, (nint)(&_v));
            }
        }
    }

    /// <summary>Move a kinematic rigidbody to a target position on the next physics step.</summary>
    public void MovePosition(System.Numerics.Vector3 target)
    {
        unsafe
        {
            var _target = new Vec3 { X = target.X, Y = target.Y, Z = target.Z };
            var status = NativeMethods.acacia_rigidbody_move_position(Entity.Inner, (nint)(&_target));
            if (status != StatusCode.Ok)
                throw new System.InvalidOperationException($"Rigidbody.MovePosition failed: {status}");
        }
    }

    /// <summary>Rotate a kinematic rigidbody to a target rotation on the next physics step.</summary>
    public void MoveRotation(System.Numerics.Quaternion target)
    {
        unsafe
        {
            var _target = new Quat { X = target.X, Y = target.Y, Z = target.Z, W = target.W };
            var status = NativeMethods.acacia_rigidbody_move_rotation(Entity.Inner, (nint)(&_target));
            if (status != StatusCode.Ok)
                throw new System.InvalidOperationException($"Rigidbody.MoveRotation failed: {status}");
        }
    }

    /// <summary>The computed mass of the rigidbody (auto-computed from colliders or overridden).</summary>
    [HideInInspector]
    public float Mass => NativeMethods.acacia_rigidbody_get_mass(Entity.Inner);

    /// <summary>The world-space center of mass.</summary>
    [HideInInspector]
    public System.Numerics.Vector3 CenterOfMass
    {
        get
        {
            unsafe
            {
                Vec3 v;
                NativeMethods.acacia_rigidbody_get_center_of_mass(Entity.Inner, (nint)(&v));
                return new System.Numerics.Vector3(v.X, v.Y, v.Z);
            }
        }
    }

    /// <summary>Whether the rigidbody is currently sleeping (inactive due to no forces).</summary>
    [HideInInspector]
    public bool IsSleeping => NativeMethods.acacia_rigidbody_is_sleeping(Entity.Inner) != 0;

    /// <summary>Wake up a sleeping rigidbody, forcing it to participate in physics again.</summary>
    public void WakeUp() => NativeMethods.acacia_rigidbody_wake_up(Entity.Inner);

    /// <summary>Put the rigidbody to sleep.</summary>
    public void Sleep() => NativeMethods.acacia_rigidbody_sleep(Entity.Inner);
}
