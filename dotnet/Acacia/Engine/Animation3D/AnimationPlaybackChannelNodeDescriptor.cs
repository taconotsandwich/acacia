#nullable enable

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationPlaybackChannelNodeDescriptor(
    AnimationNodeId Id,
    IReadOnlyList<AnimationStateDescriptor> States
) : AnimationNodeDescriptor(Id, AnimationNodeKind.PlaybackChannel);
