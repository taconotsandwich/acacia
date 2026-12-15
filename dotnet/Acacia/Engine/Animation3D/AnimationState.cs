#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>
/// A state of a playback channel node, as <see cref="AnimationPlaybackChannelBuilder.AddState"/> returned it.
/// </summary>
public readonly record struct AnimationState(AnimationNodeId Channel, ushort Index, string Name);
