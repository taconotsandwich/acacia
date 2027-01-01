#nullable enable
using System.Numerics;

namespace Acacia.Engine.Cloth;

/// <summary>
/// Cloth simulation component providing Position-Based Dynamics (PBD) cloth
/// solving for fabric, capes, flags, banners, and soft-body deformation.
/// </summary>
/// <remarks>
/// Every property reads and writes the native component, so it shows the value
/// the cloth was authored with until a script sets another.
/// </remarks>
public sealed partial class Cloth : Component3D
{
    internal Cloth(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    /// <summary>Stretch constraint stiffness (0..1). Default 1.0.</summary>
    [Range(0f, 1f)]
    public float StretchStiffness
    {
        get
        {
            float value;
            unsafe
            {
                ThrowIfFailed(NativeMethods.acacia_cloth_get_stretch_stiffness(Entity, (nint)(&value)));
            }
            return value;
        }
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_stretch_stiffness(Entity, value));
        }
    }

    /// <summary>Bend constraint stiffness (0..1). Default 0.0.</summary>
    [Range(0f, 1f)]
    public float BendStiffness
    {
        get
        {
            float value;
            unsafe
            {
                ThrowIfFailed(NativeMethods.acacia_cloth_get_bend_stiffness(Entity, (nint)(&value)));
            }
            return value;
        }
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_bend_stiffness(Entity, value));
        }
    }

    /// <summary>Velocity damping factor (0..1). Default 0.0.</summary>
    [Range(0f, 1f)]
    public float Damping
    {
        get
        {
            float value;
            unsafe
            {
                ThrowIfFailed(NativeMethods.acacia_cloth_get_damping(Entity, (nint)(&value)));
            }
            return value;
        }
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_damping(Entity, value));
        }
    }

    /// <summary>Constant external acceleration applied to all cloth particles (wind, etc.).</summary>
    public Vector3 ExternalAcceleration
    {
        get
        {
            float x,
                y,
                z;
            unsafe
            {
                ThrowIfFailed(
                    NativeMethods.acacia_cloth_get_external_acceleration(Entity, (nint)(&x), (nint)(&y), (nint)(&z))
                );
            }
            return new Vector3(x, y, z);
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_external_acceleration(Entity, value.X, value.Y, value.Z));
        }
    }

    /// <summary>Whether gravity is applied. Default true.</summary>
    public bool UseGravity
    {
        get
        {
            byte value;
            unsafe
            {
                ThrowIfFailed(NativeMethods.acacia_cloth_get_use_gravity(Entity, (nint)(&value)));
            }
            return value != 0;
        }
        set { ThrowIfFailed(NativeMethods.acacia_cloth_set_use_gravity(Entity, value ? (byte)1 : (byte)0)); }
    }

    /// <summary>
    /// Gravity applied to all cloth particles while <see cref="UseGravity"/> is on.
    /// Default (0, -9.81, 0).
    /// </summary>
    public Vector3 Gravity
    {
        get
        {
            float x,
                y,
                z;
            unsafe
            {
                ThrowIfFailed(NativeMethods.acacia_cloth_get_gravity(Entity, (nint)(&x), (nint)(&y), (nint)(&z)));
            }
            return new Vector3(x, y, z);
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_gravity(Entity, value.X, value.Y, value.Z));
        }
    }

    /// <summary>Surface friction coefficient (0..1). Default 0.0.</summary>
    [Range(0f, 1f)]
    public float Friction
    {
        get
        {
            float value;
            unsafe
            {
                ThrowIfFailed(NativeMethods.acacia_cloth_get_friction(Entity, (nint)(&value)));
            }
            return value;
        }
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_friction(Entity, value));
        }
    }

    /// <summary>Self-collision distance. 0 disables self-collision. Default 0.0.</summary>
    public float SelfCollisionDistance
    {
        get
        {
            float value;
            unsafe
            {
                ThrowIfFailed(NativeMethods.acacia_cloth_get_self_collision_distance(Entity, (nint)(&value)));
            }
            return value;
        }
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_self_collision_distance(Entity, value));
        }
    }

    /// <summary>World collision skin thickness. Default 0.0.</summary>
    public float WorldCollisionDistance
    {
        get
        {
            float value;
            unsafe
            {
                ThrowIfFailed(NativeMethods.acacia_cloth_get_world_collision_distance(Entity, (nint)(&value)));
            }
            return value;
        }
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_world_collision_distance(Entity, value));
        }
    }

    /// <summary>Number of constraint solver substeps per tick. Default 10.</summary>
    public int SolverFrequency
    {
        get
        {
            uint value;
            unsafe
            {
                ThrowIfFailed(NativeMethods.acacia_cloth_get_solver_frequency(Entity, (nint)(&value)));
            }
            return checked((int)value);
        }
        set
        {
            if (value <= 0)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    $"{nameof(value)} must be greater than zero."
                );
            ThrowIfFailed(NativeMethods.acacia_cloth_set_solver_frequency(Entity, (uint)value));
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw ClothConfigException.From(status, NativeErrors.Describe("Native Cloth call failed", status));
    }
}
