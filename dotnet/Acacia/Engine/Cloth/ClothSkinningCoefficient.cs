#nullable enable
using System.Runtime.InteropServices;

namespace Acacia.Engine.Cloth;

/// <summary>
/// Per-vertex skinning coefficient controlling how much a cloth vertex
/// can deviate from its base skinned position.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct ClothSkinningCoefficient
{
    private readonly float _maxDistance;
    private readonly float _collisionSphereDistance;

    public ClothSkinningCoefficient(float maxDistance, float collisionSphereDistance)
    {
        _maxDistance = RuntimeReferenceGuards.RequireNonNegative(maxDistance, nameof(maxDistance));
        _collisionSphereDistance = RuntimeReferenceGuards.RequireNonNegative(
            collisionSphereDistance,
            nameof(collisionSphereDistance)
        );
    }

    /// <summary>
    /// Maximum distance the vertex can move from its skinned position.
    /// 0 = fully pinned, float.MaxValue = fully simulated.
    /// </summary>
    public float MaxDistance
    {
        get => _maxDistance;
        init => _maxDistance = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
    }

    /// <summary>
    /// Collision sphere radius at this vertex.
    /// </summary>
    public float CollisionSphereDistance
    {
        get => _collisionSphereDistance;
        init => _collisionSphereDistance = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
    }
}
