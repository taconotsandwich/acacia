#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationPlaybackChannelSnapshot(
    ushort Node,
    ushort State,
    float? NormalizedTime,
    AnimationTransitionSnapshot? Transition
);
