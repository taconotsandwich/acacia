#nullable enable
using System.Numerics;
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationFullBodyIKBoneSetting(
    BoneIndex Bone,
    float RotationStiffness = 0f,
    float PositionStiffness = 0f,
    Vector3 PreferredAngles = default,
    bool UsePreferredAngles = false,
    AnimationAxisLimit XLimit = default,
    AnimationAxisLimit YLimit = default,
    AnimationAxisLimit ZLimit = default
);
