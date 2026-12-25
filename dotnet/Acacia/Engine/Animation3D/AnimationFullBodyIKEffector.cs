#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationFullBodyIKEffector(
    BoneIndex Bone,
    AnimationParameterId TargetPosition,
    AnimationParameterId TargetRotation,
    float PositionAlpha = 1f,
    float RotationAlpha = 1f,
    float Strength = 1f,
    ushort ChainDepth = 4
);
