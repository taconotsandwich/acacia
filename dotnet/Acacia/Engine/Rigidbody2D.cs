#nullable enable
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// Per-rigidbody render-rate interpolation mode for 2D physics. <see cref="Interpolate"/>
/// causes the renderer to lerp between the previous and current physics-step
/// global transform of this body.
/// </summary>
public enum Interpolation2D : byte
{
    None = 0,
    Interpolate = 1,
}

/// <summary>
/// 2D rigid body component. Wraps the native <c>Rigidbody2D</c> backed by rapier2d.
/// Mirrors <see cref="Rigidbody"/> for the 2D physics world.
/// </summary>
public sealed partial class Rigidbody2D : Component
{
    internal Rigidbody2D(EntityRef entity) { Entity = entity; Transform = new Transform(entity.Inner); }

    /// <summary>
    /// Wrap an entity's Rigidbody2D for FFI access. The wrapper itself is
    /// always valid; reading or writing its properties will only succeed if
    /// the underlying entity actually carries a <c>Rigidbody2D</c> component
    /// (declare it in the scene file or insert it via the editor).
    /// </summary>
    /// <remarks>
    /// 2D physics components aren't yet exposed through <see cref="Component.Get{T}"/>
    /// / <see cref="Component.Require{T}"/> (those go through the auto-generated
    /// <c>ManagedComponentKind</c> table, which currently only covers 3D
    /// components). Use this helper from a script when you know a node has a
    /// <c>Rigidbody2D</c> attached.
    /// </remarks>
    public static Rigidbody2D Of(EntityRef entity) => new(entity);

    /// <summary>Gravity scale applied to this body. <c>0</c> disables gravity for this body.</summary>
    [Range(0f, 10f)]
    public float GravityScale
    {
        get { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); return data.GravityScale; } }
        set { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); data.GravityScale = value; NativeMethods.acacia_rigidbody_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Linear damping coefficient.</summary>
    [Range(0f, 100f)]
    public float LinearDamping
    {
        get { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); return data.LinearDamping; } }
        set { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); data.LinearDamping = value; NativeMethods.acacia_rigidbody_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Angular damping coefficient (scalar in 2D).</summary>
    [Range(0f, 100f)]
    public float AngularDamping
    {
        get { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); return data.AngularDamping; } }
        set { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); data.AngularDamping = value; NativeMethods.acacia_rigidbody_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Optional explicit mass override. <c>null</c> means mass is computed from colliders.</summary>
    public float? MassOverride
    {
        get
        {
            unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); return data.HasMassOverride != 0 ? data.MassOverride : null; }
        }
        set
        {
            unsafe
            {
                FfiRigidbody2D data;
                NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data));
                if (value == null) { data.HasMassOverride = 0; data.MassOverride = 0f; }
                else { data.HasMassOverride = 1; data.MassOverride = value.Value; }
                NativeMethods.acacia_rigidbody_2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Lock rotation around Z. (2D bodies only rotate around Z.)</summary>
    public bool FreezeRotation
    {
        get { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); return data.FreezeRotation != 0; } }
        set { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); data.FreezeRotation = value ? (byte)1 : (byte)0; NativeMethods.acacia_rigidbody_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Per-axis position lock for the X and Y components.</summary>
    public BVec2 FreezePosition
    {
        get { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); return data.FreezePosition; } }
        set { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); data.FreezePosition = value; NativeMethods.acacia_rigidbody_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Body type controls how the body responds to forces and constraints.</summary>
    public BodyType BodyType
    {
        get { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); return data.BodyType; } }
        set { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); data.BodyType = value; NativeMethods.acacia_rigidbody_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>
    /// Continuous collision detection flag. Field is round-tripped through the
    /// FFI but is not yet wired to rapier; CCD runtime behavior ships later.
    /// </summary>
    [Tooltip("Continuous collision detection (reserved; not yet wired)")]
    public bool CcdEnabled
    {
        get { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); return data.CcdEnabled != 0; } }
        set { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); data.CcdEnabled = value ? (byte)1 : (byte)0; NativeMethods.acacia_rigidbody_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>
    /// Which 2D physics world this body lives in. Default world is <c>0</c>.
    /// Changing this between two writes triggers a rapier-side body rebuild.
    /// </summary>
    public uint WorldId
    {
        get { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); return data.WorldId; } }
        set { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); data.WorldId = value; NativeMethods.acacia_rigidbody_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Render-rate interpolation mode for this body.</summary>
    public Interpolation2D Interpolation
    {
        get { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); return (Interpolation2D)data.Interpolation; } }
        set { unsafe { FfiRigidbody2D data; NativeMethods.acacia_rigidbody_2d_get(Entity.Inner, (nint)(&data)); data.Interpolation = (byte)value; NativeMethods.acacia_rigidbody_2d_set(Entity.Inner, (nint)(&data)); } }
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
                NativeMethods.acacia_rigidbody_2d_get_linear_velocity(Entity.Inner, (nint)(&v));
                return new Vector2(v.X, v.Y);
            }
        }
        set
        {
            unsafe
            {
                var v = new Vec2 { X = value.X, Y = value.Y };
                NativeMethods.acacia_rigidbody_2d_set_linear_velocity(Entity.Inner, (nint)(&v));
            }
        }
    }

    /// <summary>Angular velocity (scalar, radians/sec). Read live from the rapier body.</summary>
    [HideInInspector]
    public float AngularVelocity
    {
        get
        {
            unsafe { float v; NativeMethods.acacia_rigidbody_2d_get_angular_velocity(Entity.Inner, (nint)(&v)); return v; }
        }
        set => NativeMethods.acacia_rigidbody_2d_set_angular_velocity(Entity.Inner, value);
    }

    /// <summary>Queue a continuous force for the next physics step.</summary>
    public void AddForce(Vector2 force)
    {
        unsafe
        {
            var f = new Vec2 { X = force.X, Y = force.Y };
            NativeMethods.acacia_rigidbody_2d_apply_force(Entity.Inner, (nint)(&f), (byte)ForceMode2D.Force);
        }
    }

    /// <summary>Queue a force using the specified mode.</summary>
    public void AddForce(Vector2 force, ForceMode2D mode)
    {
        unsafe
        {
            var f = new Vec2 { X = force.X, Y = force.Y };
            NativeMethods.acacia_rigidbody_2d_apply_force(Entity.Inner, (nint)(&f), (byte)mode);
        }
    }

    /// <summary>Queue an instant impulse for the next physics step.</summary>
    public void AddImpulse(Vector2 impulse)
    {
        unsafe
        {
            var i = new Vec2 { X = impulse.X, Y = impulse.Y };
            NativeMethods.acacia_rigidbody_2d_apply_impulse(Entity.Inner, (nint)(&i));
        }
    }

    /// <summary>Queue a continuous torque (scalar) for the next physics step.</summary>
    public void AddTorque(float torque) =>
        NativeMethods.acacia_rigidbody_2d_apply_torque(Entity.Inner, torque);

    /// <summary>Queue an instant torque impulse (scalar) for the next physics step.</summary>
    public void AddTorqueImpulse(float impulse) =>
        NativeMethods.acacia_rigidbody_2d_apply_torque_impulse(Entity.Inner, impulse);

    /// <summary>Wake up a sleeping body so it participates in physics again.</summary>
    public void WakeUp() => NativeMethods.acacia_rigidbody_2d_wake_up(Entity.Inner);
}

/// <summary>
/// 2D force application mode. <see cref="Force"/> is integrated over the next
/// step; <see cref="Impulse"/> is applied instantly.
/// </summary>
public enum ForceMode2D : byte
{
    Force = 0,
    Impulse = 1,
}
