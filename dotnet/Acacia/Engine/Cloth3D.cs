#nullable enable
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Cloth3D simulation component providing Position-Based Dynamics (PBD) cloth
/// solving for fabric, capes, flags, banners, and soft-body deformation.
/// </summary>
public sealed class Cloth3D : Component3D
{
    internal Cloth3D(EntityRef entity) { Entity = entity; Transform3D = Transform3D.For(entity.Inner); }

    /// <summary>Stretch constraint stiffness (0..1). Default 1.0.</summary>
    [Range(0f, 1f)]
    public float StretchStiffness
    {
        get => _stretchStiffness;
        set
        {
            _stretchStiffness = value;
            NativeMethods.acacia_cloth_set_stretch_stiffness(Entity.Inner, value);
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
            _bendStiffness = value;
            NativeMethods.acacia_cloth_set_bend_stiffness(Entity.Inner, value);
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
            _damping = value;
            NativeMethods.acacia_cloth_set_damping(Entity.Inner, value);
        }
    }
    private float _damping = 0.0f;

    /// <summary>Constant external acceleration applied to all cloth particles (wind, etc.).</summary>
    public System.Numerics.Vector3 ExternalAcceleration
    {
        get => _externalAcceleration;
        set
        {
            _externalAcceleration = value;
            NativeMethods.acacia_cloth_set_external_acceleration(Entity.Inner, value.X, value.Y, value.Z);
        }
    }
    private System.Numerics.Vector3 _externalAcceleration;

    /// <summary>Whether gravity is applied. Default true.</summary>
    public bool UseGravity
    {
        get => _useGravity;
        set
        {
            _useGravity = value;
            NativeMethods.acacia_cloth_set_use_gravity(Entity.Inner, value ? (byte)1 : (byte)0);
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
            _friction = value;
            NativeMethods.acacia_cloth_set_friction(Entity.Inner, value);
        }
    }
    private float _friction = 0.0f;

    /// <summary>Self-collision distance. 0 disables self-collision. Default 0.0.</summary>
    public float SelfCollisionDistance
    {
        get => _selfCollisionDistance;
        set
        {
            _selfCollisionDistance = value;
            NativeMethods.acacia_cloth_set_self_collision_distance(Entity.Inner, value);
        }
    }
    private float _selfCollisionDistance = 0.0f;

    /// <summary>World collision skin thickness. Default 0.0.</summary>
    public float WorldCollisionDistance
    {
        get => _worldCollisionDistance;
        set
        {
            _worldCollisionDistance = value;
            NativeMethods.acacia_cloth_set_world_collision_distance(Entity.Inner, value);
        }
    }
    private float _worldCollisionDistance = 0.0f;

    /// <summary>Number of constraint solver substeps per tick. Default 10.</summary>
    public uint SolverFrequency
    {
        get => _solverFrequency;
        set
        {
            _solverFrequency = value;
            NativeMethods.acacia_cloth_set_solver_frequency(Entity.Inner, value);
        }
    }
    private uint _solverFrequency = 10;

    /// <summary>Set per-vertex skinning coefficients.</summary>
    public void SetCoefficients(ClothSkinningCoefficient[] coefficients)
    {
        unsafe
        {
            fixed (ClothSkinningCoefficient* ptr = coefficients)
            {
                NativeMethods.acacia_cloth_set_coefficients(Entity.Inner, (nint)ptr, coefficients.Length);
            }
        }
    }

    /// <summary>Add a capsule collider for cloth-body collision.</summary>
    public void AddCapsuleCollider(
        System.Numerics.Vector3 start,
        System.Numerics.Vector3 end,
        float radius)
    {
        NativeMethods.acacia_cloth_add_capsule_collider(
            Entity.Inner,
            start.X, start.Y, start.Z,
            end.X, end.Y, end.Z,
            radius);
    }

    /// <summary>Add a sphere collider for cloth-body collision.</summary>
    public void AddSphereCollider(System.Numerics.Vector3 center, float radius)
    {
        NativeMethods.acacia_cloth_add_sphere_collider(
            Entity.Inner,
            center.X, center.Y, center.Z,
            radius);
    }
}
