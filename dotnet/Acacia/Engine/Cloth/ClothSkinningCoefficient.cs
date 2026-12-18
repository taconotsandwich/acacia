#nullable enable
using System.Runtime.InteropServices;

namespace Acacia.Engine.Cloth;

/// <summary>
/// Per-vertex skinning coefficient controlling how much a cloth vertex
/// can deviate from its base skinned position.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public struct ClothSkinningCoefficient
{
    public ClothSkinningCoefficient(float maxDistance, float collisionSphereDistance)
    {
        MaxDistance = RuntimeReferenceGuards.RequireNonNegative(maxDistance, nameof(maxDistance));
        CollisionSphereDistance = RuntimeReferenceGuards.RequireNonNegative(
            collisionSphereDistance,
            nameof(collisionSphereDistance)
        );
    }

    /// <summary>
    /// Maximum distance the vertex can move from its skinned position.
    /// 0 = fully pinned, float.MaxValue = fully simulated.
    /// </summary>
    public float MaxDistance;

    /// <summary>
    /// Collision sphere radius at this vertex.
    /// </summary>
    public float CollisionSphereDistance;
}
