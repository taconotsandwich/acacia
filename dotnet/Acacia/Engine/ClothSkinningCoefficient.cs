#nullable enable
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Per-vertex skinning coefficient controlling how much a cloth vertex
/// can deviate from its base skinned position.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public struct ClothSkinningCoefficient
{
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
