#nullable enable
using System.Numerics;

namespace Acacia.Engine.Cloth;

/// <summary>
/// Cloth simulation component providing Position-Based Dynamics (PBD) cloth
/// solving for fabric, capes, flags, banners, and soft-body deformation.
/// </summary>
public sealed partial class Cloth : Component3D
{
    internal Cloth(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>Stretch constraint stiffness (0..1). Default 1.0.</summary>
    [Range(0f, 1f)]
    public float StretchStiffness
    {
        get => _stretchStiffness;
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_stretch_stiffness(Entity.Inner, value));
            _stretchStiffness = value;
        }
    }
    private float _stretchStiffness = 1.0f;

    /// <summary>Bend constraint stiffness (0..1). Default 0.0.</summary>
    [Range(0f, 1f)]
    public float BendStiffness
    {
        get => _bendStiffness;
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_bend_stiffness(Entity.Inner, value));
            _bendStiffness = value;
        }
    }
    private float _bendStiffness = 0.0f;

    /// <summary>Velocity damping factor (0..1). Default 0.0.</summary>
    [Range(0f, 1f)]
    public float Damping
    {
        get => _damping;
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_damping(Entity.Inner, value));
            _damping = value;
        }
    }
    private float _damping = 0.0f;

    /// <summary>Constant external acceleration applied to all cloth particles (wind, etc.).</summary>
    public Vector3 ExternalAcceleration
    {
        get => _externalAcceleration;
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_cloth_set_external_acceleration(Entity.Inner, value.X, value.Y, value.Z)
            );
            _externalAcceleration = value;
        }
    }
    private Vector3 _externalAcceleration;

    /// <summary>Whether gravity is applied. Default true.</summary>
    public bool UseGravity
    {
        get => _useGravity;
        set
        {
            ThrowIfFailed(NativeMethods.acacia_cloth_set_use_gravity(Entity.Inner, value ? (byte)1 : (byte)0));
            _useGravity = value;
        }
    }
    private bool _useGravity = true;

    /// <summary>Surface friction coefficient (0..1). Default 0.0.</summary>
    [Range(0f, 1f)]
    public float Friction
    {
        get => _friction;
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_friction(Entity.Inner, value));
            _friction = value;
        }
    }
    private float _friction = 0.0f;

    /// <summary>Self-collision distance. 0 disables self-collision. Default 0.0.</summary>
    public float SelfCollisionDistance
    {
        get => _selfCollisionDistance;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_self_collision_distance(Entity.Inner, value));
            _selfCollisionDistance = value;
        }
    }
    private float _selfCollisionDistance = 0.0f;

    /// <summary>World collision skin thickness. Default 0.0.</summary>
    public float WorldCollisionDistance
    {
        get => _worldCollisionDistance;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_cloth_set_world_collision_distance(Entity.Inner, value));
            _worldCollisionDistance = value;
        }
    }
    private float _worldCollisionDistance = 0.0f;

    /// <summary>Number of constraint solver substeps per tick. Default 10.</summary>
    public uint SolverFrequency
    {
        get => _solverFrequency;
        set
        {
            if (value == 0)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    $"{nameof(value)} must be greater than zero."
                );
            ThrowIfFailed(NativeMethods.acacia_cloth_set_solver_frequency(Entity.Inner, value));
            _solverFrequency = value;
        }
    }
    private uint _solverFrequency = 10;

    /// <summary>Set per-vertex skinning coefficients.</summary>
    public void SetCoefficients(ClothSkinningCoefficient[] coefficients)
    {
        ArgumentNullException.ThrowIfNull(coefficients);
        for (int i = 0; i < coefficients.Length; i++)
        {
            RuntimeReferenceGuards.RequireNonNegative(
                coefficients[i].MaxDistance,
                $"{nameof(coefficients)}[{i}].{nameof(ClothSkinningCoefficient.MaxDistance)}"
            );
            RuntimeReferenceGuards.RequireNonNegative(
                coefficients[i].CollisionSphereDistance,
                $"{nameof(coefficients)}[{i}].{nameof(ClothSkinningCoefficient.CollisionSphereDistance)}"
            );
        }

        if (coefficients.Length == 0)
        {
            ThrowIfFailed(NativeMethods.acacia_cloth_set_coefficients(Entity.Inner, IntPtr.Zero, 0));
            return;
        }

        unsafe
        {
            fixed (ClothSkinningCoefficient* ptr = coefficients)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_cloth_set_coefficients(Entity.Inner, (nint)ptr, coefficients.Length)
                );
            }
        }
    }

    /// <summary>
    /// Skin the cloth against a capsule carried by <paramref name="collider"/>.
    /// The segment and radius are given in that entity's local space, and the
    /// capsule follows the entity's transform for as long as it lives.
    /// </summary>
    public void AddCapsuleCollider(EntityRef collider, Vector3 start, Vector3 end, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(start, nameof(start));
        RuntimeReferenceGuards.RequireFinite(end, nameof(end));
        radius = RuntimeReferenceGuards.RequirePositive(radius, nameof(radius));
        ThrowIfFailed(
            NativeMethods.acacia_cloth_add_capsule_collider(
                Entity.Inner,
                collider.Inner,
                start.X,
                start.Y,
                start.Z,
                end.X,
                end.Y,
                end.Z,
                radius
            )
        );
    }

    /// <summary>
    /// Skin the cloth against a capsule carried by another component's entity.
    /// </summary>
    public void AddCapsuleCollider(Component3D collider, Vector3 start, Vector3 end, float radius)
    {
        ArgumentNullException.ThrowIfNull(collider);
        AddCapsuleCollider(collider.Entity, start, end, radius);
    }

    /// <summary>
    /// Skin the cloth against a sphere carried by <paramref name="collider"/>.
    /// The center and radius are given in that entity's local space, and the
    /// sphere follows the entity's transform for as long as it lives.
    /// </summary>
    public void AddSphereCollider(EntityRef collider, Vector3 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        radius = RuntimeReferenceGuards.RequirePositive(radius, nameof(radius));
        ThrowIfFailed(
            NativeMethods.acacia_cloth_add_sphere_collider(
                Entity.Inner,
                collider.Inner,
                center.X,
                center.Y,
                center.Z,
                radius
            )
        );
    }

    /// <summary>
    /// Skin the cloth against a sphere carried by another component's entity.
    /// </summary>
    public void AddSphereCollider(Component3D collider, Vector3 center, float radius)
    {
        ArgumentNullException.ThrowIfNull(collider);
        AddSphereCollider(collider.Entity, center, radius);
    }

    /// <summary>
    /// Stop skinning the cloth against every shape that references
    /// <paramref name="collider"/>. Works after the entity has been despawned.
    /// </summary>
    public void RemoveCollider(EntityRef collider)
    {
        ThrowIfFailed(NativeMethods.acacia_cloth_remove_collider(Entity.Inner, collider.Inner));
    }

    /// <summary>
    /// Stop skinning the cloth against every shape that references another
    /// component's entity.
    /// </summary>
    public void RemoveCollider(Component3D collider)
    {
        ArgumentNullException.ThrowIfNull(collider);
        RemoveCollider(collider.Entity);
    }

    /// <summary>Stop skinning the cloth against every body collider.</summary>
    public void ClearColliders()
    {
        ThrowIfFailed(NativeMethods.acacia_cloth_clear_colliders(Entity.Inner));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native Cloth call failed", status));
    }
}
