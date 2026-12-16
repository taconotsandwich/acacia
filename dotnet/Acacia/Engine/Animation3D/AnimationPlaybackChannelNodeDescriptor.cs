#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationPlaybackChannelNodeDescriptor(
    AnimationNodeId Id,
    IReadOnlyList<AnimationStateDescriptor> States
) : AnimationNodeDescriptor(Id, AnimationNodeKind.PlaybackChannel);
