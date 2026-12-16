#nullable enable

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationTransitionSnapshot(
    ushort Target,
    float? TargetNormalizedTime,
    float Progress,
    bool Frozen
);
