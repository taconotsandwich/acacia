#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationMotionMatchNodeDescriptor(
    AnimationNodeId Id,
    AssetRef<MotionDatabaseAsset> Database,
    float PoseWeight,
    float TrajectoryWeight,
    byte QueryRate,
    float InertializeDuration,
    float ChangeThreshold,
    bool AsyncQueries,
    AnimationParameterId? DesiredVelocity,
    AnimationParameterId? DesiredFacing,
    float SteeringHalfLife
) : AnimationNodeDescriptor(Id, AnimationNodeKind.MotionMatch);
