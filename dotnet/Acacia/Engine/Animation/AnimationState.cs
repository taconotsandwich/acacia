#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>
/// A state of an animation graph playback channel node.
/// </summary>
public readonly record struct AnimationState(AnimationNodeId Channel, ushort Index, string Name);
