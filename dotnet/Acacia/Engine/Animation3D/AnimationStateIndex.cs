#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>
/// The index of a state within its playback channel, as <see cref="AnimationPlaybackChannelBuilder.AddState"/> assigned
/// it.
/// </summary>
public readonly record struct AnimationStateIndex(uint Value);
