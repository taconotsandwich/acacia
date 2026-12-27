#nullable enable

namespace Acacia.Engine.Animation2D;

/// <summary>
/// One authored row of a <see cref="RagdollMapping2D"/>: a named 2D skeleton
/// bone paired with its linked 2D physics body entity and physics blend weight.
/// </summary>
public struct RagdollBoneEntry2D
{
    /// <summary>Bone name in the entity's <see cref="Skeleton2DAsset"/>.</summary>
    public string BoneName { get; set; }

    /// <summary>Linked 2D rigid body entity, if assigned.</summary>
    public Entity? BodyEntity { get; set; }

    /// <summary>Physics blend weight in [0, 1] (`0` animated, `1` simulated).</summary>
    public float PhysicsWeight { get; set; }

    public RagdollBoneEntry2D()
    {
        BoneName = string.Empty;
        BodyEntity = null;
        PhysicsWeight = 1f;
    }

    public RagdollBoneEntry2D(string boneName, Entity? bodyEntity, float physicsWeight = 1f)
    {
        ArgumentNullException.ThrowIfNull(boneName);
        BoneName = boneName;
        BodyEntity = bodyEntity;
        PhysicsWeight = physicsWeight;
    }
}
