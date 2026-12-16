#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <param name="Target">The animator to observe.</param>
/// <param name="Mode">What to do while the signal is absent.</param>
public readonly record struct ObserveSpriteFinishedTaskConfig(
    AnimatorTarget Target = default,
    AnimationObservation Mode = AnimationObservation.Check
);
