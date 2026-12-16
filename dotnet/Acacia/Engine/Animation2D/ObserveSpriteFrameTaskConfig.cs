#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <param name="Frame">The frame index to look for.</param>
/// <param name="Target">The animator to observe.</param>
/// <param name="Mode">What to do while the signal is absent.</param>
public readonly record struct ObserveSpriteFrameTaskConfig(
    int Frame,
    AnimatorTarget Target = default,
    AnimationObservation Mode = AnimationObservation.Check
);
