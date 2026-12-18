#nullable enable
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
using System.Numerics;
using Acacia.Engine.Physics3D;

namespace Acacia.Engine.Animation3D;

/// <summary>A rigid body's attachment to a skeleton bone; physics has no scale channel.</summary>
public readonly record struct RagdollBoneBinding(
    int BoneIndex,
    Rigidbody3D Body,
    Vector3 BodyOffsetPosition,
    Quaternion BodyOffsetRotation,
    float PhysicsWeight = 1f
)
{
    public RagdollBoneBinding(int boneIndex, Rigidbody3D body, float physicsWeight = 1f)
        : this(boneIndex, body, Vector3.Zero, Quaternion.Identity, physicsWeight) { }
}
#endif
